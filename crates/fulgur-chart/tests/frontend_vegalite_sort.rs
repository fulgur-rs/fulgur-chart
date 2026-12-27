//! `encoding.<channel>.sort` on discrete Vega-Lite scales.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec};

const DATA: &str = r#"{"values":[
  {"c":"b","g":"y","v":1},{"c":"c","g":"x","v":3},{"c":"a","g":"y","v":2},
  {"c":"b","g":"x","v":4}]}"#;

fn bar(x_sort: &str, color_sort: &str) -> ChartSpec {
    let json = format!(
        r#"{{"mark":"bar","data":{DATA},"encoding":{{
          "x":{{"field":"c","type":"nominal"{x_sort}}},
          "y":{{"field":"v","type":"quantitative"}},
          "color":{{"field":"g","type":"nominal"{color_sort}}}}}}}"#
    );
    let lenient = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

/// Series names in color domain (legend) order. Stacks keep their series bottom to
/// top in Vega-Lite's stack order, and the legend order maps them back.
fn series_names(spec: &ChartSpec) -> Vec<&str> {
    let names = spec.series.iter().map(|series| series.name.as_str());
    let mut names: Vec<&str> = match &spec.legend_options.order {
        Some(order) => order
            .iter()
            .map(|&index| spec.series[index].name.as_str())
            .collect(),
        None => names.collect(),
    };
    if spec.legend_options.reverse {
        names.reverse();
    }
    names
}

#[test]
fn discrete_axes_and_colors_sort_ascending_by_default() {
    let spec = bar("", "");
    assert_eq!(spec.categories, ["a", "b", "c"]);
    assert_eq!(series_names(&spec), ["x", "y"]);
    // Values follow their categories: x=[a:0, b:4, c:3], y=[a:2, b:1, c:0]. The
    // stack runs bottom to top in descending color order, so y comes first.
    assert_eq!(spec.series[0].values, [2.0, 1.0, 0.0]);
    assert_eq!(spec.series[1].values, [0.0, 4.0, 3.0]);
}

#[test]
fn named_orders_null_and_arrays() {
    assert_eq!(
        bar(r#","sort":"descending""#, "").categories,
        ["c", "b", "a"]
    );
    assert_eq!(bar(r#","sort":null"#, "").categories, ["b", "c", "a"]);
    assert_eq!(bar(r#","sort":["c"]"#, "").categories, ["c", "b", "a"]);
    assert_eq!(
        series_names(&bar("", r#","sort":"descending""#)),
        ["y", "x"]
    );
}

#[test]
fn sort_by_encoding_sums_a_stacked_measure() {
    // Stacked totals: a=2, b=5, c=3.
    assert_eq!(bar(r#","sort":"-y""#, "").categories, ["b", "c", "a"]);
    assert_eq!(
        bar(r#","sort":{"encoding":"y","order":"ascending"}"#, "").categories,
        ["a", "c", "b"]
    );
}

#[test]
fn sort_by_field_uses_the_requested_op() {
    assert_eq!(
        bar(
            r#","sort":{"field":"v","op":"max","order":"descending"}"#,
            ""
        )
        .categories,
        ["b", "c", "a"]
    );
    assert_eq!(
        bar(r#","sort":{"op":"count","order":"descending"}"#, "").categories,
        // b has two records; the a/c tie keeps data order.
        ["b", "c", "a"]
    );
}

#[test]
fn rect_and_arc_follow_the_sort() {
    let rect = vegalite::parse(
        r#"{"mark":"rect","data":{"values":[{"d":"Tue","h":"PM","v":1},{"d":"Mon","h":"AM","v":2}]},
        "encoding":{"x":{"field":"d","type":"nominal","sort":["Mon","Tue"]},
          "y":{"field":"h","type":"nominal","sort":"descending"},
          "color":{"field":"v","type":"quantitative"}}}"#,
        true,
    )
    .unwrap();
    let ChartKind::VegaRect {
        x_labels, y_labels, ..
    } = &rect.kind
    else {
        panic!("rect expected");
    };
    assert_eq!(x_labels, &["Mon", "Tue"]);
    assert_eq!(y_labels, &["PM", "AM"]);

    let pie = vegalite::parse(
        r#"{"mark":"arc","data":{"values":[{"k":"b","v":1},{"k":"a","v":2}]},
        "encoding":{"theta":{"field":"v","type":"quantitative"},"color":{"field":"k","type":"nominal"}}}"#,
        true,
    )
    .unwrap();
    assert_eq!(pie.categories, ["a", "b"]);
}

#[test]
fn categorical_line_accepts_sort_in_strict_mode() {
    let spec = vegalite::parse(
        r#"{"mark":"line","data":{"values":[{"d":"Tue","v":1},{"d":"Mon","v":2}]},
        "encoding":{"x":{"field":"d","type":"ordinal","sort":["Mon","Tue"]},
          "y":{"field":"v","type":"quantitative"}}}"#,
        true,
    )
    .unwrap();
    assert_eq!(spec.categories, ["Mon", "Tue"]);
    assert_eq!(spec.series[0].values, [2.0, 1.0]);
}

#[test]
fn invalid_sorts_are_rejected() {
    for sort in [
        r#""sideways""#,
        r#"{"field":"v","op":"mode"}"#,
        "3",
        r#"["a",{}]"#,
    ] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{
              "x":{{"field":"c","type":"nominal","sort":{sort}}},
              "y":{{"field":"v","type":"quantitative"}}}}}}"#
        );
        for strict in [false, true] {
            assert!(
                vegalite::parse(&json, strict).is_err(),
                "{sort} strict={strict}"
            );
        }
    }
}

#[test]
fn typed_schema_keeps_an_explicit_null_sort() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    for sort in [
        "null",
        r#""-y""#,
        r#"["b","a"]"#,
        r#"{"encoding":"y","order":null}"#,
        r#"{"field":"v","op":"sum","order":"descending"}"#,
    ] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{
              "x":{{"field":"c","type":"nominal","sort":{sort}}},
              "y":{{"field":"v","type":"quantitative"}}}}}}"#
        );
        let typed: VegaLiteSpec =
            serde_json::from_str(&json).unwrap_or_else(|error| panic!("{sort}: {error}"));
        let round_trip = serde_json::to_value(&typed).unwrap();
        let expected: serde_json::Value = serde_json::from_str(sort).unwrap();
        assert_eq!(round_trip["encoding"]["x"]["sort"], expected, "{sort}");
    }
}

fn bar_with(data: &str, x: &str, y: &str) -> ChartSpec {
    let json = format!(
        r#"{{"mark":"bar","data":{{"values":{data}}},"encoding":{{"x":{x},"y":{y},
          "color":{{"field":"g","type":"nominal"}}}}}}"#
    );
    vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"))
}

#[test]
fn valid_min_and_max_sorts_rank_string_values() {
    let data = r#"[{"c":"b","s":"m","g":"x","v":1},{"c":"a","s":"z","g":"x","v":1},
                   {"c":"a","s":"k","g":"y","v":1},{"c":"d","s":null,"g":"x","v":1}]"#;
    let y = r#"{"field":"v","type":"quantitative"}"#;
    let sort = |op: &str, order: &str| {
        bar_with(
            data,
            &format!(
                r#"{{"field":"c","type":"nominal",
                    "sort":{{"field":"s","op":"{op}","order":"{order}"}}}}"#
            ),
            y,
        )
        .categories
    };
    // a has two valid strings, b one, d none.
    assert_eq!(sort("valid", "descending"), ["a", "b", "d"]);
    // min: a=k < b=m; max: a=z > b=m. A category without values sorts last.
    assert_eq!(sort("min", "ascending"), ["a", "b", "d"]);
    assert_eq!(sort("max", "ascending"), ["b", "a", "d"]);
    assert_eq!(sort("max", "descending"), ["a", "b", "d"]);
}

#[test]
fn stacked_sort_by_an_untyped_measure_sums_it() {
    // Stacked totals: A=5+5=10, B=8. The per-row minimum would rank B first.
    let data = r#"[{"c":"B","g":"x","v":8},{"c":"A","g":"x","v":5},{"c":"A","g":"y","v":5}]"#;
    let spec = bar_with(
        data,
        r#"{"field":"c","type":"nominal","sort":"-y"}"#,
        r#"{"field":"v"}"#,
    );
    assert_eq!(spec.categories, ["A", "B"]);
}

#[test]
fn typed_schema_accepts_a_sort_on_a_horizontal_bar_y() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    let json = format!(
        r#"{{"mark":"bar","data":{DATA},"encoding":{{
          "y":{{"field":"c","type":"nominal","sort":"-x"}},
          "x":{{"field":"v","type":"quantitative"}}}}}}"#
    );
    let typed: VegaLiteSpec = serde_json::from_str(&json).unwrap_or_else(|error| panic!("{error}"));
    let round_trip = serde_json::to_value(&typed).unwrap();
    assert_eq!(round_trip["encoding"]["y"]["sort"], "-x");
    // The runtime agrees: categories ranked by their x totals (b=5, c=3, a=2).
    assert_eq!(
        vegalite::parse(&json, true).unwrap().categories,
        ["b", "c", "a"]
    );
}

#[test]
fn numeric_sort_arrays_survive_a_typed_schema_round_trip() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    let json = r#"{"mark":"bar","data":{"values":[{"c":1,"v":1},{"c":2,"v":2}]},
      "encoding":{"x":{"field":"c","type":"ordinal","sort":[2,1]},
        "y":{"field":"v","type":"quantitative"}}}"#;
    let typed: VegaLiteSpec = serde_json::from_str(json).unwrap();
    let round_trip = serde_json::to_string(&typed).unwrap();
    assert_eq!(vegalite::parse(json, true).unwrap().categories, ["2", "1"]);
    assert_eq!(
        vegalite::parse(&round_trip, true).unwrap().categories,
        ["2", "1"]
    );
}

#[test]
fn temporal_area_and_trail_reject_a_color_sort_in_strict_mode() {
    for mark in ["area", "trail"] {
        let json = format!(
            r#"{{"mark":"{mark}","data":{{"values":[
              {{"t":"2024-01-01","v":1,"g":"a"}},{{"t":"2024-01-02","v":2,"g":"b"}}]}},
              "encoding":{{"x":{{"field":"t","type":"temporal"}},
                "y":{{"field":"v","type":"quantitative"}},
                "color":{{"field":"g","type":"nominal","sort":"descending"}}}}}}"#
        );
        let error = vegalite::parse(&json, true).expect_err(mark);
        assert!(error.contains("sort"), "{mark}: {error}");
    }
}

#[test]
fn field_sorts_rank_categories_before_aggregation() {
    let json = r#"{"mark":"bar","data":{"values":[{"c":"A","v":1},{"c":"B","v":5}]},
      "encoding":{"x":{"field":"c","type":"nominal",
          "sort":{"field":"v","op":"sum","order":"descending"}},
        "y":{"field":"v","aggregate":"sum","type":"quantitative"}}}"#;
    assert_eq!(vegalite::parse(json, true).unwrap().categories, ["B", "A"]);
}

#[test]
fn mean_and_median_sorts_survive_large_values() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"B","s":1.5e308,"v":1},{"c":"A","s":1e308,"v":1},{"c":"A","s":1e308,"v":1}]},
      "encoding":{"x":{"field":"c","type":"nominal","sort":{"field":"s","op":"OP"}},
        "y":{"field":"v","type":"quantitative"}}}"#;
    for op in ["mean", "median"] {
        let spec = vegalite::parse(&json.replace("OP", op), true).unwrap();
        assert_eq!(spec.categories, ["A", "B"], "{op}");
    }
}

#[test]
fn field_sorts_honor_a_disabled_stack() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"A","g":"p","v":5},{"c":"A","g":"q","v":5},{"c":"B","g":"p","v":8}]},
      "encoding":{"x":{"field":"c","type":"nominal","sort":SORT},
        "y":{"field":"v","aggregate":"sum","type":"quantitative","stack":null},
        "color":{"field":"g","type":"nominal"}}}"#;
    for sort in [r#"{"field":"v"}"#, r#""y""#] {
        let spec = vegalite::parse(&json.replace("SORT", sort), true).unwrap();
        assert_eq!(spec.categories, ["A", "B"], "{sort}");
    }
}

fn assert_wrapper_keeps_fills(unit: &str) {
    assert_wrapper_keeps_fills_in(unit, true);
}

fn assert_wrapper_keeps_fills_in(unit: &str, strict: bool) {
    use fulgur_chart::font::DEFAULT_FONT;
    use fulgur_chart::layout;
    use fulgur_chart::scene::Prim;
    use fulgur_chart::text::TextMeasurer;
    let wrapped = format!(r#"{{"hconcat":[{unit}]}}"#);
    let fills = |json: &str| {
        let mut spec = vegalite::parse(json, strict).unwrap();
        // Compare the marks alone, without the legend symbols.
        spec.legend_options.vega_legends.clear();
        if let ChartKind::VegaComposition(root) = &mut spec.kind {
            root.legends_mut().legends.clear();
        }
        let scene =
            layout::build_scene_checked(&spec, &TextMeasurer::new(DEFAULT_FONT).unwrap()).unwrap();
        fn collect(items: &[Prim], output: &mut Vec<String>) {
            for item in items {
                match item {
                    Prim::Rect { fill, h, .. } if *h > 20.0 => output.push(format!("{fill:?}")),
                    Prim::Line { stroke, .. } => output.push(format!("{stroke:?}")),
                    Prim::Path {
                        fill: Some(fill), ..
                    }
                    | Prim::ClippedPath {
                        fill: Some(fill), ..
                    } => output.push(format!("{fill:?}")),
                    Prim::Polyline { stroke, .. } | Prim::StyledPolyline { stroke, .. } => {
                        output.push(format!("{stroke:?}"))
                    }
                    Prim::Circle { fill, .. } | Prim::ClippedCircle { fill, .. } => {
                        output.push(format!("{fill:?}"))
                    }
                    Prim::Group { children, .. } => collect(children, output),
                    _ => {}
                }
            }
        }
        let mut output = Vec::new();
        collect(&scene.items, &mut output);
        output
    };
    let standalone = fills(unit);
    assert!(!standalone.is_empty());
    assert_eq!(fills(&wrapped), standalone, "{unit}");
}

#[test]
fn a_composition_wrapper_keeps_the_sorted_color_mapping() {
    assert_wrapper_keeps_fills(
        r#"{"mark":"bar","data":{"values":[
        {"c":"x","g":"b","v":1},{"c":"x","g":"a","v":2}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal"}}}"#,
    );
}

#[test]
fn a_composition_wrapper_keeps_an_unstacked_value_sorted_color_mapping() {
    assert_wrapper_keeps_fills(
        r#"{"mark":"bar","data":{"values":[
        {"c":"x","g":"a","v":5},{"c":"y","g":"a","v":5},{"c":"x","g":"b","v":8}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"v","type":"quantitative","stack":null},
        "color":{"field":"g","type":"nominal","sort":"-y"}}}"#,
    );
}

#[test]
fn a_composition_wrapper_stacks_like_the_unit_parser() {
    // The unit parser reads only the value channel's `stack`, so `x.stack` (accepted
    // outside strict mode) leaves the area stacked.
    assert_wrapper_keeps_fills_in(
        r#"{"mark":"area","data":{"values":[
        {"c":"x","g":"a","v":5},{"c":"y","g":"a","v":5},
        {"c":"x","g":"b","v":8},{"c":"y","g":"b","v":4}]},
      "encoding":{"x":{"field":"c","type":"nominal","stack":null},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal","sort":"-y"}}}"#,
        false,
    );
}

#[test]
fn a_composition_wrapper_keeps_an_offset_grouped_value_sorted_color_mapping() {
    assert_wrapper_keeps_fills(
        r#"{"mark":"bar","data":{"values":[
        {"c":"x","g":"a","v":5},{"c":"y","g":"a","v":5},{"c":"x","g":"b","v":8}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "xOffset":{"field":"g","type":"nominal","sort":"-y"},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal","sort":"-y"}}}"#,
    );
}

#[test]
fn a_field_sort_beside_an_encoding_sort_on_a_count_parses() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"A","g":"p"},{"c":"B","g":"p"},{"c":"B","g":"q"}]},
      "encoding":{"x":{"field":"c","type":"nominal","sort":"-y"},
        "y":{"aggregate":"count","type":"quantitative"},
        "color":{"field":"g","type":"nominal","sort":{"op":"count","order":"descending"}}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, ["B", "A"]);
}

#[test]
fn distinct_sorts_count_null_as_a_value() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"B","s":"x","v":1},{"c":"B","s":"x","v":1},
        {"c":"A","s":"x","v":1},{"c":"A","s":null,"v":1}]},
      "encoding":{"x":{"field":"c","type":"nominal",
          "sort":{"field":"s","op":"distinct","order":"descending"}},
        "y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(vegalite::parse(json, true).unwrap().categories, ["A", "B"]);
}

#[test]
fn a_composition_wrapper_keeps_a_rule_color_mapping() {
    assert_wrapper_keeps_fills(
        r#"{"mark":"rule","data":{"values":[
        {"c":"x","g":"b","v":1},{"c":"y","g":"a","v":2}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal"}}}"#,
    );
}

#[test]
fn channels_on_one_field_keep_their_own_sorts() {
    let json = r#"{"mark":"rect","data":{"values":[
        {"k":"a","v":1},{"k":"b","v":2}]},
      "encoding":{"x":{"field":"k","type":"nominal","sort":"ascending"},
        "y":{"field":"k","type":"nominal","sort":"descending"},
        "color":{"field":"v","type":"quantitative"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    let debug = format!("{:?}", spec.kind);
    let x = debug.find("x_labels").expect(&debug);
    let y = debug.find("y_labels").expect(&debug);
    assert!(debug[x..y].contains(r#"["a", "b"]"#), "{debug}");
    assert!(debug[y..].contains(r#"["b", "a"]"#), "{debug}");
}

#[test]
fn horizontal_bars_use_the_categorical_y_sort() {
    let json = r#"{"mark":"bar","data":{"values":[{"c":"a","v":1},{"c":"b","v":2}]},
      "encoding":{"x":{"field":"v","type":"quantitative","sort":"ascending"},
        "y":{"field":"c","type":"nominal","sort":"descending"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, ["b", "a"]);
    assert_eq!(spec.series[0].values, [2.0, 1.0]);
}

#[test]
fn mixed_type_domains_keep_numbers_in_numeric_order() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"other","v":1},{"c":10,"v":2},{"c":2,"v":3}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(
        vegalite::parse(json, true).unwrap().categories,
        ["2", "10", "other"]
    );
}

#[test]
fn pie_categories_follow_the_color_channel_sort() {
    let json = r#"{"mark":"arc","data":{"values":[{"k":"a","v":1},{"k":"b","v":2}]},
      "encoding":{"theta":{"field":"v","type":"quantitative"},
        "x":{"field":"k","type":"nominal","sort":"ascending"},
        "color":{"field":"k","type":"nominal","sort":"descending"}}}"#;
    assert_eq!(vegalite::parse(json, false).unwrap().categories, ["b", "a"]);
}

#[test]
fn pre_aggregation_field_sorts_resolve_per_channel() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"k":"a","s":1,"v":1},{"k":"b","s":2,"v":2}]},
      "encoding":{"x":{"field":"k","type":"nominal","sort":{"field":"s","op":"min"}},
        "y":{"field":"v","aggregate":"sum","type":"quantitative"},
        "color":{"field":"k","type":"nominal",
          "sort":{"field":"s","op":"min","order":"descending"}}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, ["a", "b"]);
    assert_eq!(series_names(&spec), ["b", "a"]);
}

#[test]
fn distinct_sorts_keep_value_types_apart() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"B","s":2,"v":1},{"c":"B","s":2,"v":1},
        {"c":"A","s":1,"v":1},{"c":"A","s":"1","v":1}]},
      "encoding":{"x":{"field":"c","type":"nominal",
          "sort":{"field":"s","op":"distinct","order":"descending"}},
        "y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(vegalite::parse(json, true).unwrap().categories, ["A", "B"]);
}

#[test]
fn distinct_sorts_count_equal_numbers_once() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"A","s":1,"v":1},{"c":"A","s":1.0,"v":1},
        {"c":"B","s":1,"v":1},{"c":"B","s":2,"v":1}]},
      "encoding":{"x":{"field":"c","type":"nominal",
          "sort":{"field":"s","op":"distinct","order":"descending"}},
        "y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(vegalite::parse(json, true).unwrap().categories, ["B", "A"]);
}

#[test]
fn an_untyped_category_field_is_not_a_stacked_measure() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"B","v":1},{"c":"A","v":2}]},
      "encoding":{"x":{"field":"c","sort":{"field":"c"}},
        "y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(vegalite::parse(json, true).unwrap().categories, ["A", "B"]);
}

#[test]
fn a_color_sort_on_the_category_field_is_not_a_stacked_measure() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"B","v":1},{"c":"A","v":2}]},
      "encoding":{"x":{"field":"c"},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"c","sort":{"field":"c"}}}}"#;
    assert_eq!(
        series_names(&vegalite::parse(json, false).unwrap()),
        ["A", "B"]
    );
}

#[test]
fn grouped_bars_accept_an_equivalent_offset_sort_spelling() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"x","g":"a","v":1},{"c":"x","g":"b","v":2}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "xOffset":{"field":"g","type":"nominal","sort":"-y"},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal","sort":{"encoding":"y","order":"descending"}}}}"#;
    assert_eq!(
        series_names(&vegalite::parse(json, true).unwrap()),
        ["b", "a"]
    );
}

#[test]
fn an_all_null_sum_sort_ranks_as_zero() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"B","s":-1,"v":1},{"c":"A","s":null,"v":1}]},
      "encoding":{"x":{"field":"c","type":"nominal",
          "sort":{"field":"s","op":"sum","order":"descending"}},
        "y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(vegalite::parse(json, true).unwrap().categories, ["A", "B"]);
}

#[test]
fn grouped_bars_accept_count_sorts_with_and_without_a_field() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"x","g":"a","v":1},{"c":"x","g":"b","v":2},{"c":"y","g":"b","v":3}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "xOffset":{"field":"g","type":"nominal","sort":{"op":"count","order":"descending"}},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal",
          "sort":{"field":"v","op":"count","order":"descending"}}}}"#;
    assert_eq!(
        series_names(&vegalite::parse(json, true).unwrap()),
        ["b", "a"]
    );
}

#[test]
fn large_integer_categories_keep_their_exact_order() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":1000000000000000000,"v":1},{"c":999999999999999999,"v":2}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(
        vegalite::parse(json, true).unwrap().categories,
        ["999999999999999999", "1000000000000000000"]
    );
}

#[test]
fn integral_floats_order_with_the_integers_they_equal() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":1000000000000000000,"v":1},{"c":1e18,"v":2},{"c":999999999999999999,"v":3}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "y":{"field":"v","type":"quantitative"}}}"#;
    let categories = vegalite::parse(json, true).unwrap().categories;
    assert_eq!(categories[0], "999999999999999999", "{categories:?}");
}

#[test]
fn an_unsorted_channel_keeps_its_default_order() {
    let json = r#"{"mark":"rect","data":{"values":[
        {"k":"a","v":1},{"k":"b","v":2}]},
      "encoding":{"x":{"field":"k","type":"nominal","sort":"descending"},
        "y":{"field":"k","type":"nominal"},
        "color":{"field":"v","type":"quantitative"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    let debug = format!("{:?}", spec.kind);
    let x = debug.find("x_labels").expect(&debug);
    let y = debug.find("y_labels").expect(&debug);
    assert!(debug[x..y].contains(r#"["b", "a"]"#), "{debug}");
    assert!(debug[y..].contains(r#"["a", "b"]"#), "{debug}");
}

#[test]
fn grouped_bars_reject_an_offset_sorted_apart_from_color() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"x","g":"a","v":1},{"c":"x","g":"b","v":2}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "xOffset":{"field":"g","type":"nominal","sort":"descending"},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal","sort":"ascending"}}}"#;
    for strict in [false, true] {
        let error = vegalite::parse(json, strict).unwrap_err().to_string();
        assert!(error.contains("xOffset.sort"), "{error}");
    }
    let matching = json.replace(r#""sort":"descending""#, r#""sort":"ascending""#);
    assert_eq!(
        series_names(&vegalite::parse(&matching, true).unwrap()),
        ["a", "b"]
    );
}

#[test]
fn grouped_bars_without_color_follow_the_offset_sort() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"x","g":"a","v":1},{"c":"x","g":"b","v":2}]},
      "encoding":{"x":{"field":"c","type":"nominal"},
        "xOffset":{"field":"g","type":"nominal","sort":"descending"},
        "y":{"field":"v","type":"quantitative"}}}"#;
    for strict in [false, true] {
        assert_eq!(
            series_names(&vegalite::parse(json, strict).unwrap()),
            ["b", "a"]
        );
    }
}

#[cfg(feature = "geo")]
#[test]
fn a_composition_wrapper_keeps_a_geoshape_color_mapping() {
    assert_wrapper_keeps_fills(
        r#"{"mark":"geoshape","data":{"values":[
        {"type":"Feature","properties":{"g":"b"},
         "geometry":{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]]]}},
        {"type":"Feature","properties":{"g":"a"},
         "geometry":{"type":"Polygon","coordinates":[[[20,0],[30,0],[30,10],[20,10],[20,0]]]}}]},
      "encoding":{"color":{"field":"g","type":"nominal"}}}"#,
    );
}

#[test]
fn a_composition_wrapper_keeps_a_temporal_line_color_mapping() {
    assert_wrapper_keeps_fills(
        r#"{"mark":"line","data":{"values":[
        {"t":"2024-01-01","g":"a","v":1},{"t":"2024-01-02","g":"a","v":2},
        {"t":"2024-01-01","g":false,"v":3},{"t":"2024-01-02","g":false,"v":1}]},
      "encoding":{"x":{"field":"t","type":"temporal"},
        "y":{"field":"v","type":"quantitative"},
        "color":{"field":"g","type":"nominal"}}}"#,
    );
}

#[test]
fn an_uncolored_bar_field_sort_sums_with_or_without_aggregate() {
    let raw = r#"{"mark":"bar","data":{"values":[{"c":"a","v":5},{"c":"a","v":5},{"c":"b","v":8}]},
      "encoding":{"x":{"field":"c","type":"nominal",
          "sort":{"field":"v","order":"descending"}},
        "y":{"field":"v","type":"quantitative"AGG}}}"#;
    for aggregate in ["", r#","aggregate":"sum""#] {
        let spec = vegalite::parse(&raw.replace("AGG", aggregate), true).unwrap();
        assert_eq!(spec.categories, ["a", "b"], "{aggregate}");
    }
}
