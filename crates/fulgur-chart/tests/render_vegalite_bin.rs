//! Vega-Lite `bin` on `x` / `y`: histograms and pre-binned ranged bars.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, Color, VegaRulePosition, VegaRuleShape};
use fulgur_chart::layout;
use fulgur_chart::scene::{Prim, Scene};
use fulgur_chart::text::TextMeasurer;

type Rect = (f64, f64, f64, f64);

fn rects(scene: &Scene, fill: Color) -> Vec<Rect> {
    fn collect(items: &[Prim], fill: Color, output: &mut Vec<Rect>) {
        for item in items {
            match item {
                Prim::Rect {
                    x,
                    y,
                    w,
                    h,
                    fill: f,
                } if *f == fill => output.push((*x, *y, *w, *h)),
                Prim::Group { children, .. } => collect(children, fill, output),
                _ => {}
            }
        }
    }
    let mut output = Vec::new();
    collect(&scene.items, fill, &mut output);
    output
}

const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 1.0,
};

fn parse_both(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(lenient, strict);
    strict
}

fn spec(encoding: &str) -> String {
    format!(
        r##"{{"width":400,"height":200,"mark":{{"type":"bar","color":"red"}},
          "data":{{"values":[{{"v":1.5}},{{"v":7}},{{"v":8}},{{"v":22}},{{"v":null}}]}},
          "encoding":{encoding}}}"##
    )
}

/// `(start, end, value)` of each bin, in data order.
fn bars(spec: &ChartSpec, horizontal: bool) -> Vec<(f64, f64, f64)> {
    let ChartKind::VegaRule(data) = &spec.kind else {
        panic!("histogram should use the range renderer: {:?}", spec.kind);
    };
    data.segments
        .iter()
        .map(|segment| {
            let (bin, value) = if horizontal {
                ([segment.y1, segment.y2], [segment.x1, segment.x2])
            } else {
                ([segment.x1, segment.x2], [segment.y1, segment.y2])
            };
            let number = |position| match position {
                VegaRulePosition::Quantitative(value) => value,
                other => panic!("expected a quantitative position, got {other:?}"),
            };
            // The measure spans the zero baseline to the value.
            assert_eq!(value[1], VegaRulePosition::Baseline);
            (number(bin[0]), number(bin[1]), number(value[0]))
        })
        .collect()
}

#[test]
fn histogram_counts_records_per_bin() {
    let spec = parse_both(&spec(
        r#"{"x":{"field":"v","bin":true},"y":{"aggregate":"count"}}"#,
    ));
    // Extent 1.5..22 -> step 5 from 0 to 25; the null record is its own (empty) bin.
    let mut bins = bars(&spec, false);
    bins.retain(|(_, _, count)| *count > 0.0);
    assert_eq!(bins, [(0.0, 5.0, 1.0), (5.0, 10.0, 2.0), (20.0, 25.0, 1.0)]);
    let ChartKind::VegaRule(data) = &spec.kind else {
        unreachable!()
    };
    assert!(matches!(
        data.shape,
        VegaRuleShape::Rect {
            x_spacing: Some(1.0),
            y_spacing: None,
            ..
        }
    ));
    // The bin axis spans the bins exactly, labels their boundaries, and has no zero.
    assert_eq!((spec.x_axis.min, spec.x_axis.max), (Some(0.0), Some(25.0)));
    assert_eq!(spec.x_axis.ticks.step_size, Some(5.0));
    assert!(!spec.x_axis.begin_at_zero);
    assert_eq!(
        spec.x_axis.title.as_ref().map(|title| title.text.as_str()),
        Some("v (binned)")
    );
    assert!(spec.y_axis.begin_at_zero);
}

#[test]
fn histogram_bars_leave_a_one_pixel_bin_gap() {
    let spec = parse_both(&spec(
        r#"{"x":{"field":"v","bin":{"step":10}},"y":{"aggregate":"count"}}"#,
    ));
    let scene = layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap())
        .expect("histogram should render");
    let mut drawn = rects(&scene, RED);
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Bins 0-10 (3 records) and 20-30 (1 record) on a 0..30 axis.
    assert_eq!(drawn.len(), 2, "{drawn:?}");
    let bin_width = (drawn[1].0 + drawn[1].2) - drawn[0].0 - drawn[0].2;
    let gap = drawn[1].0 - (drawn[0].0 + drawn[0].2);
    assert!((bin_width - 2.0 * (drawn[0].2 + 1.0)).abs() < 1e-6);
    assert!(
        gap > drawn[0].2,
        "the empty middle bin leaves a gap: {drawn:?}"
    );
}

#[test]
fn horizontal_histogram_bins_y() {
    let spec = parse_both(&spec(
        r#"{"y":{"field":"v","bin":{"maxbins":3}},"x":{"aggregate":"count"}}"#,
    ));
    // maxbins 3 over 1.5..22: step 10, bins 0..30.
    let mut bins = bars(&spec, true);
    bins.retain(|(_, _, count)| *count > 0.0);
    assert_eq!(bins, [(0.0, 10.0, 3.0), (20.0, 30.0, 1.0)]);
    assert_eq!((spec.y_axis.min, spec.y_axis.max), (Some(0.0), Some(30.0)));
}

#[test]
fn pre_binned_data_uses_bin_binned_with_x2() {
    let spec = parse_both(
        r##"{"mark":{"type":"bar","color":"red"},
          "data":{"values":[{"s":0,"e":10,"n":3},{"s":10,"e":20,"n":7}]},
          "encoding":{"x":{"field":"s","bin":"binned","type":"quantitative"},
            "x2":{"field":"e"},"y":{"field":"n","type":"quantitative"}}}"##,
    );
    assert_eq!(bars(&spec, false), [(0.0, 10.0, 3.0), (10.0, 20.0, 7.0)]);
    assert_eq!(
        spec.x_axis.title.as_ref().map(|title| title.text.as_str()),
        Some("s, e")
    );
}

#[test]
fn bin_errors() {
    for encoding in [
        r#"{"x":{"field":"v","bin":true,"type":"nominal"},"y":{"aggregate":"count"}}"#,
        r#"{"x":{"field":"v","bin":{"anchor":1}},"y":{"aggregate":"count"}}"#,
        r#"{"x":{"field":"v","bin":true},"x2":{"field":"v"},"y":{"aggregate":"count"}}"#,
        r#"{"x":{"field":"v"},"y":{"aggregate":"count"},"opacity":{"field":"v","bin":true}}"#,
    ] {
        let error = vegalite::parse(&spec(encoding), false).expect_err(encoding);
        assert!(error.contains("bin"), "{encoding}: {error}");
    }
}

#[test]
fn typed_schema_accepts_bins() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    for encoding in [
        r#"{"x":{"field":"v","bin":true},"y":{"aggregate":"count"}}"#,
        r#"{"x":{"field":"v","bin":{"maxbins":20.0,"nice":false,"extent":[0.0,30.0]}},"y":{"aggregate":"count"}}"#,
        r#"{"x":{"field":"s","bin":"binned"},"x2":{"field":"e"},"y":{"field":"n"}}"#,
    ] {
        let json = format!(r#"{{"mark":"bar","data":{{"values":[]}},"encoding":{encoding}}}"#);
        let typed: VegaLiteSpec =
            serde_json::from_str(&json).unwrap_or_else(|error| panic!("{encoding}: {error}"));
        let expected: serde_json::Value = serde_json::from_str(encoding).unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap()["encoding"], expected);
    }
}

#[test]
fn two_dimensional_binned_rect_parses() {
    parse_both(
        r##"{"mark":"rect","data":{"values":[{"a":1,"b":2},{"a":8,"b":9}]},
          "encoding":{"x":{"field":"a","bin":true},"y":{"field":"b","bin":true}}}"##,
    );
}

#[test]
fn colored_histogram_stacks_within_each_bin() {
    let spec = parse_both(
        r##"{"mark":"bar","data":{"values":[{"v":1,"c":"a"},{"v":2,"c":"b"},{"v":3,"c":"a"},{"v":15,"c":"b"}]},
          "encoding":{"x":{"field":"v","bin":{"step":10}},"y":{"aggregate":"count"},
            "color":{"field":"c","type":"nominal"}}}"##,
    );
    let ChartKind::VegaRule(data) = &spec.kind else {
        panic!("histogram should use the range renderer: {:?}", spec.kind);
    };
    let spans: Vec<_> = data
        .segments
        .iter()
        .map(|segment| (segment.x1, segment.y2, segment.y1))
        .collect();
    let q = VegaRulePosition::Quantitative;
    assert_eq!(
        spans,
        [
            (q(0.0), q(1.0), q(3.0)),
            (q(0.0), q(0.0), q(1.0)),
            (q(10.0), q(0.0), q(1.0)),
        ]
    );
}

#[test]
fn public_schema_accepts_raw_binned_rects() {
    for spec in [
        r##"{"mark":"rect","data":{"values":[{"a":1,"b":2}]},
          "encoding":{"x":{"field":"a","bin":true},"y":{"field":"b","bin":{"maxbins":5}}}}"##,
        r##"{"mark":"rect","data":{"values":[{"a":1,"b":2}]},
          "encoding":{"y":{"field":"b","bin":true},"x":{"field":"a","type":"quantitative"}}}"##,
    ] {
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(spec)
            .unwrap_or_else(|error| panic!("{error}: {spec}"));
    }
}

#[test]
fn histogram_stack_option_overlays_or_normalizes() {
    let spans = |stack: &str| {
        let spec = parse_both(&format!(
            r##"{{"mark":"bar","data":{{"values":[{{"v":1,"c":"a"}},{{"v":2,"c":"b"}},{{"v":3,"c":"a"}}]}},
              "encoding":{{"x":{{"field":"v","bin":{{"step":10}}}},"y":{{"aggregate":"count","stack":{stack}}},
                "color":{{"field":"c","type":"nominal"}}}}}}"##
        ));
        let ChartKind::VegaRule(data) = &spec.kind else {
            panic!("histogram should use the range renderer: {:?}", spec.kind);
        };
        data.segments
            .iter()
            .map(|segment| (segment.y2, segment.y1))
            .collect::<Vec<_>>()
    };
    let q = VegaRulePosition::Quantitative;
    assert_eq!(
        spans("null"),
        [
            (VegaRulePosition::Baseline, q(2.0)),
            (VegaRulePosition::Baseline, q(1.0))
        ]
    );
    let normalized = spans("\"normalize\"");
    let close = |position: VegaRulePosition, expected: f64| matches!(position, VegaRulePosition::Quantitative(v) if (v - expected).abs() < 1e-12);
    assert!(
        close(normalized[0].0, 1.0 / 3.0) && close(normalized[0].1, 1.0),
        "{normalized:?}"
    );
    assert!(
        close(normalized[1].0, 0.0) && close(normalized[1].1, 1.0 / 3.0),
        "{normalized:?}"
    );
}

#[test]
fn horizontal_pre_binned_bars_accept_a_value_stack_in_the_schema() {
    let spec = r##"{"mark":"bar","data":{"values":[{"s":0,"e":10,"n":3}]},
      "encoding":{"y":{"field":"s","bin":"binned","type":"quantitative"},"y2":{"field":"e"},
        "x":{"field":"n","type":"quantitative","stack":null}}}"##;
    serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(spec)
        .unwrap_or_else(|error| panic!("{error}"));
    parse_both(spec);
}

fn histogram_spans(encoding: &str, values: &str) -> Vec<(VegaRulePosition, VegaRulePosition)> {
    let spec = parse_both(&format!(
        r##"{{"mark":"bar","data":{{"values":{values}}},"encoding":{encoding}}}"##
    ));
    let ChartKind::VegaRule(data) = &spec.kind else {
        panic!("histogram should use the range renderer: {:?}", spec.kind);
    };
    data.segments
        .iter()
        .map(|segment| (segment.y2, segment.y1))
        .collect()
}

#[test]
fn uncolored_binned_bars_overlay_by_default_and_stack_when_asked() {
    let values = r#"[{"v":1,"n":2},{"v":2,"n":3}]"#;
    let q = VegaRulePosition::Quantitative;
    assert_eq!(
        histogram_spans(
            r#"{"x":{"field":"v","bin":{"step":10}},"y":{"field":"n"}}"#,
            values
        ),
        [
            (VegaRulePosition::Baseline, q(2.0)),
            (VegaRulePosition::Baseline, q(3.0))
        ]
    );
    assert_eq!(
        histogram_spans(
            r#"{"x":{"field":"v","bin":{"step":10}},"y":{"field":"n","stack":"zero"}}"#,
            values
        ),
        [(q(0.0), q(2.0)), (q(2.0), q(5.0))]
    );
}

#[test]
fn normalized_histogram_survives_overflowing_totals() {
    let spans = histogram_spans(
        r#"{"x":{"field":"v","bin":{"step":10}},"y":{"field":"n","stack":"normalize"},
            "color":{"field":"c","type":"nominal"}}"#,
        r#"[{"v":1,"n":1e308,"c":"a"},{"v":2,"n":1e308,"c":"b"}]"#,
    );
    let q = VegaRulePosition::Quantitative;
    assert_eq!(spans, [(q(0.5), q(1.0)), (q(0.0), q(0.5))]);
}

#[test]
fn histogram_color_sort_leaves_the_stack_alone() {
    let spans = histogram_spans(
        r#"{"x":{"field":"v","bin":{"step":10}},"y":{"aggregate":"count"},
            "color":{"field":"c","type":"nominal","sort":"descending"}}"#,
        r#"[{"v":1,"c":"a"},{"v":2,"c":"b"},{"v":3,"c":"b"}]"#,
    );
    let q = VegaRulePosition::Quantitative;
    // "b" (2) is at the bottom, whatever the order of the colors.
    assert_eq!(spans, [(q(2.0), q(3.0)), (q(0.0), q(2.0))]);
}

#[test]
fn stacked_histogram_color_sort_by_measure_uses_the_sum() {
    // b: 8 + 8 = 16 across two bins, a: 10 in one bin. "-y" ranks b first, so b gets
    // the first palette slot; the stack starts from "b" either way.
    let spec = parse_both(
        r##"{"mark":"bar","data":{"values":[{"v":1,"n":8,"c":"b"},{"v":15,"n":8,"c":"b"},{"v":2,"n":10,"c":"a"}]},
          "encoding":{"x":{"field":"v","bin":{"step":10}},"y":{"field":"n","aggregate":"sum"},
            "color":{"field":"c","type":"nominal","sort":"-y"}}}"##,
    );
    let ChartKind::VegaRule(data) = &spec.kind else {
        panic!("histogram should use the range renderer: {:?}", spec.kind);
    };
    let q = VegaRulePosition::Quantitative;
    let first_bin: Vec<_> = data
        .segments
        .iter()
        .filter(|segment| segment.x1 == q(0.0))
        .map(|segment| (segment.y2, segment.y1))
        .collect();
    assert!(first_bin.contains(&(q(0.0), q(8.0))), "{first_bin:?}");
    assert!(first_bin.contains(&(q(8.0), q(18.0))), "{first_bin:?}");
}

#[test]
fn histogram_stacks_start_from_the_last_color() {
    let spans = histogram_spans(
        r#"{"x":{"field":"v","bin":{"step":10}},"y":{"aggregate":"count"},
            "color":{"field":"c","type":"nominal"}}"#,
        r#"[{"v":1,"c":"b"},{"v":2,"c":"b"},{"v":3,"c":"a"}]"#,
    );
    let q = VegaRulePosition::Quantitative;
    // As on ordinary bars: "b" (2) is at the bottom, "a" (1) on top.
    assert_eq!(spans, [(q(0.0), q(2.0)), (q(2.0), q(3.0))]);
}

#[test]
fn ranged_color_null_sort_survives_a_schema_round_trip() {
    let spec = r##"{"mark":"bar","data":{"values":[{"a":0,"b":10,"n":1,"c":"b"}]},
      "encoding":{"x":{"field":"a","bin":"binned"},"x2":{"field":"b"},"y":{"field":"n"},
        "color":{"field":"c","type":"nominal","sort":null}}}"##;
    let typed: fulgur_chart::schema::VegaLiteSpec = serde_json::from_str(spec).unwrap();
    let value = serde_json::to_value(&typed).unwrap();
    assert_eq!(
        value["encoding"]["color"].get("sort"),
        Some(&serde_json::Value::Null),
        "{value}"
    );
}

#[test]
fn records_without_a_bin_leave_aggregates_alone() {
    let q = VegaRulePosition::Quantitative;
    // The null value has no bin, so it must not form a group that "mean" rejects.
    let spans = histogram_spans(
        r#"{"x":{"field":"v","bin":{"step":10}},"y":{"field":"n","aggregate":"mean"}}"#,
        r#"[{"v":1,"n":2},{"v":null,"n":null}]"#,
    );
    assert_eq!(spans, [(VegaRulePosition::Baseline, q(2.0))]);
    // Likewise for values outside an explicit extent.
    let spans = histogram_spans(
        r#"{"x":{"field":"v","bin":{"step":10,"extent":[0,10]}},"y":{"field":"n","aggregate":"mean"}}"#,
        r#"[{"v":1,"n":2},{"v":50,"n":null}]"#,
    );
    assert_eq!(spans, [(VegaRulePosition::Baseline, q(2.0))]);
}

#[test]
fn histograms_accept_a_matching_bar_orient() {
    for (orient, encoding) in [
        (
            "\"vertical\"",
            r#"{"x":{"field":"v","bin":true},"y":{"aggregate":"count"}}"#,
        ),
        (
            "\"horizontal\"",
            r#"{"y":{"field":"v","bin":true},"x":{"aggregate":"count"}}"#,
        ),
        // An explicit null orient is the same as omitting it.
        (
            "null",
            r#"{"x":{"field":"v","bin":true},"y":{"aggregate":"count"}}"#,
        ),
    ] {
        parse_both(&format!(
            r##"{{"mark":{{"type":"bar","orient":{orient}}},"data":{{"values":[{{"v":1}},{{"v":7}}]}},"encoding":{encoding}}}"##
        ));
    }
    // Vega-Lite looks at the bins and the aggregate first, whatever `orient` says.
    let bars = |orient: &str| {
        parse_both(&format!(
            r##"{{"mark":{{"type":"bar"{orient}}},"data":{{"values":[{{"v":1}}]}},
                "encoding":{{"x":{{"field":"v","bin":true}},"y":{{"aggregate":"count"}}}}}}"##
        ))
    };
    assert_eq!(bars(r#","orient":"horizontal""#), bars(""));
}

#[test]
fn records_without_a_bin_still_count_toward_the_row_limit() {
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 1,
        ..fulgur_chart::guard::InputLimits::default()
    };
    let error = vegalite::parse_with_limits(
        r##"{"mark":"bar","data":{"values":[{"a":0,"b":10,"n":1},{"a":null,"b":null,"n":2}]},
          "encoding":{"x":{"field":"a","bin":"binned"},"x2":{"field":"b"},"y":{"field":"n"}}}"##,
        false,
        &limits,
    )
    .unwrap_err();
    assert!(error.contains("max_total_data_points"), "{error}");
}

#[test]
fn layered_histograms_drop_records_without_a_bin_before_aggregating() {
    parse_both(
        r##"{"data":{"values":[{"v":1,"n":2},{"v":null,"n":null}]},
          "layer":[{"mark":"bar","encoding":{"x":{"field":"v","bin":{"step":10}},
            "y":{"field":"n","aggregate":"mean"}}}]}"##,
    );
}

#[test]
fn pre_binned_bars_aggregate_their_value_axis() {
    let q = VegaRulePosition::Quantitative;
    for (value, expected) in [
        (
            r#"{"aggregate":"count"}"#,
            [
                (VegaRulePosition::Baseline, q(2.0)),
                (VegaRulePosition::Baseline, q(1.0)),
            ],
        ),
        (
            r#"{"field":"n","aggregate":"sum"}"#,
            [
                (VegaRulePosition::Baseline, q(5.0)),
                (VegaRulePosition::Baseline, q(4.0)),
            ],
        ),
    ] {
        let spans = histogram_spans(
            &format!(
                r#"{{"x":{{"field":"lo","bin":"binned"}},"x2":{{"field":"hi"}},"y":{value}}}"#
            ),
            r#"[{"lo":0,"hi":10,"n":2},{"lo":0,"hi":10,"n":3},{"lo":10,"hi":20,"n":4}]"#,
        );
        assert_eq!(spans, expected, "{value}");
    }
}

#[test]
fn layered_ranged_bars_honour_a_color_sort() {
    let spec = parse_both(
        r##"{"data":{"values":[{"a":0,"b":10,"c":"a"},{"a":10,"b":20,"c":"b"}]},
          "layer":[{"mark":"bar","encoding":{"x":{"field":"a","bin":"binned"},"x2":{"field":"b"},
            "y":{"field":"c","type":"nominal"},
            "color":{"field":"c","type":"nominal","sort":"descending"}}}]}"##,
    );
    let standalone = parse_both(
        r##"{"data":{"values":[{"a":0,"b":10,"c":"a"},{"a":10,"b":20,"c":"b"}]},
          "mark":"bar","encoding":{"x":{"field":"a","bin":"binned"},"x2":{"field":"b"},
            "y":{"field":"c","type":"nominal"},
            "color":{"field":"c","type":"nominal","sort":"descending"}}}"##,
    );
    let colors = |kind: &ChartKind| {
        let data = match kind {
            ChartKind::VegaRule(data) => data,
            ChartKind::VegaComposition(node) => match node.as_ref() {
                fulgur_chart::ir::VegaCompositionNode::Layer(layer) => match &layer.children[0] {
                    fulgur_chart::ir::VegaCompositionNode::Unit(leaf) => match &leaf.spec.kind {
                        ChartKind::VegaRule(data) => data,
                        other => panic!("{other:?}"),
                    },
                    other => panic!("{other:?}"),
                },
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        };
        data.segments
            .iter()
            .map(|segment| segment.color)
            .collect::<Vec<_>>()
    };
    assert_eq!(colors(&spec.kind), colors(&standalone.kind));
}

#[test]
fn typed_schema_accepts_pre_binned_value_aggregates() {
    for value in [
        r#"{"aggregate":"count"}"#,
        r#"{"field":"n","aggregate":"sum"}"#,
    ] {
        for (binned, other) in [
            (
                r#""x":{"field":"lo","bin":"binned"},"x2":{"field":"hi"}"#,
                "y",
            ),
            (
                r#""y":{"field":"lo","bin":"binned"},"y2":{"field":"hi"}"#,
                "x",
            ),
            (r#""x":{"field":"lo","bin":true}"#, "y"),
            (r#""y":{"field":"lo","bin":true}"#, "x"),
        ] {
            let spec = format!(
                r#"{{"mark":"bar","data":{{"values":[]}},"encoding":{{{binned},"{other}":{value}}}}}"#
            );
            serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&spec)
                .unwrap_or_else(|error| panic!("{error}: {spec}"));
        }
    }
}
