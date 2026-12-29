//! `encoding.<channel>.sort` on discrete Vega-Lite scales.
#![cfg(feature = "vegalite")]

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
    // As text: a bar that is absent is NaN, which never equals itself.
    assert_eq!(format!("{lenient:?}"), format!("{strict:?}"));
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
    // Values follow their categories: x=[-, b:4, c:3], y=[a:2, b:1, -]. The
    // stack runs bottom to top in descending color order, so y comes first.
    assert_eq!(spec.series[0].values[..2], [2.0, 1.0]);
    assert!(spec.series[0].values[2].is_nan());
    assert!(spec.series[1].values[0].is_nan());
    assert_eq!(spec.series[1].values[1..], [4.0, 3.0]);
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
    // min: a=k < b=m; max: a=z > b=m. A category without values ranks lowest.
    assert_eq!(sort("min", "ascending"), ["d", "a", "b"]);
    assert_eq!(sort("max", "ascending"), ["d", "b", "a"]);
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

/// The time series of three groups first seen as b, c, a.
fn time_series(mark: &str, sort: &str) -> String {
    format!(
        r#"{{"mark":"{mark}","data":{{"values":[
          {{"t":"2024-01-01T00:00:00Z","v":1,"g":"b","w":2}},{{"t":"2024-01-02T00:00:00Z","v":2,"g":"b","w":2}},
          {{"t":"2024-01-01T00:00:00Z","v":3,"g":"c","w":1}},{{"t":"2024-01-02T00:00:00Z","v":4,"g":"c","w":1}},
          {{"t":"2024-01-01T00:00:00Z","v":5,"g":"a","w":3}},{{"t":"2024-01-02T00:00:00Z","v":6,"g":"a","w":3}}]}},
          "encoding":{{"x":{{"field":"t","type":"temporal"}},
            "y":{{"field":"v","type":"quantitative"}},
            "color":{{"field":"g","type":"nominal"{sort}}}}}}}"#
    )
}

const COLOR_SORTS: [(&str, [&str; 3]); 5] = [
    ("", ["a", "b", "c"]),
    (r#","sort":"descending""#, ["c", "b", "a"]),
    (r#","sort":null"#, ["b", "c", "a"]),
    (r#","sort":["c"]"#, ["c", "b", "a"]),
    (r#","sort":{"field":"w","op":"max"}"#, ["c", "b", "a"]),
];

#[test]
fn temporal_series_follow_the_color_sort() {
    for mark in ["line", "area", "trail"] {
        for (sort, expected) in COLOR_SORTS {
            let json = time_series(mark, sort);
            let spec = vegalite::parse(&json, true).unwrap();
            assert_eq!(series_names(&spec), expected, "{mark} {sort}");
            let typed: Result<fulgur_chart::schema::vegalite::VegaLiteSpec, _> =
                serde_json::from_str(&json);
            assert!(typed.is_ok(), "{mark} {sort}: {:?}", typed.err());
        }
        assert_wrapper_keeps_fills(&time_series(mark, r#","sort":"descending""#));
    }
}

#[test]
fn temporal_x_rejects_a_sort_by_values() {
    for mark in ["line", "area", "trail"] {
        let json = time_series(mark, "")
            .replace(r#""type":"temporal""#, r#""type":"temporal","sort":"-y""#);
        let error = vegalite::parse(&json, true).expect_err(mark);
        assert!(error.contains("sort"), "{mark}: {error}");
    }
}

#[test]
fn text_colors_follow_the_color_sort() {
    let text = |sort: &str| {
        time_series("text", sort)
            .replace(
                r#""field":"t","type":"temporal""#,
                r#""field":"g","type":"nominal""#,
            )
            .replace(r#""color":"#, r#""text":{"field":"g"},"color":"#)
    };
    // Every label with its fill, once each.
    let fills = |json: &str| {
        let spec = vegalite::parse(json, true).unwrap();
        let ChartKind::VegaText(data) = spec.kind else {
            panic!("expected text marks");
        };
        data.marks
            .into_iter()
            .map(|mark| (mark.text, mark.fill))
            .collect::<std::collections::HashMap<_, _>>()
    };
    let default = fills(&text(""));
    for (sort, expected) in COLOR_SORTS {
        let sorted = fills(&text(sort));
        for (name, palette_entry) in expected.iter().zip(["a", "b", "c"]) {
            assert_eq!(sorted[*name], default[palette_entry], "{sort} {name}");
        }
        let typed: Result<fulgur_chart::schema::vegalite::VegaLiteSpec, _> =
            serde_json::from_str(&text(sort));
        assert!(typed.is_ok(), "{sort}: {:?}", typed.err());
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
    // By a field, Vega takes the smallest record; by the channel, its aggregate.
    for (sort, expected) in [(r#"{"field":"v"}"#, ["A", "B"]), (r#""y""#, ["B", "A"])] {
        let spec = vegalite::parse(&json.replace("SORT", sort), true).unwrap();
        assert_eq!(spec.categories, expected, "{sort}");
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
fn a_category_without_values_ranks_below_every_value() {
    for (order, expected) in [("ascending", ["A", "B"]), ("descending", ["B", "A"])] {
        let json = format!(
            r#"{{"mark":"bar","data":{{"values":[
                {{"c":"B","s":-1,"v":1}},{{"c":"A","s":null,"v":1}}]}},
              "encoding":{{"x":{{"field":"c","type":"nominal",
                  "sort":{{"field":"s","op":"sum","order":"{order}"}}}},
                "y":{{"field":"v","type":"quantitative"}}}}}}"#
        );
        assert_eq!(vegalite::parse(&json, true).unwrap().categories, expected);
    }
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
fn an_uncolored_bar_field_sort_sums_unless_an_aggregate_leaves_nothing_to_stack() {
    let raw = r#"{"mark":"bar","data":{"values":[
          {"c":"a","v":5,"k":"p"},{"c":"a","v":5,"k":"q"},{"c":"b","v":8,"k":"p"}]},
      "encoding":{"x":{"field":"c","type":"nominal",
          "sort":{"field":"v","order":"descending"}},
        "y":{"field":"v","type":"quantitative"AGG}COLOR}}"#;
    let sum = r#","aggregate":"sum""#;
    for (aggregate, color, expected) in [
        ("", "", ["a", "b"]),
        (sum, "", ["b", "a"]),
        // The bar's own field does not split it.
        (
            sum,
            r#","color":{"field":"c","type":"nominal"}"#,
            ["b", "a"],
        ),
        (
            sum,
            r#","color":{"field":"k","type":"nominal"}"#,
            ["a", "b"],
        ),
    ] {
        let json = raw.replace("AGG", aggregate).replace("COLOR", color);
        let spec = vegalite::parse(&json, true).unwrap();
        assert_eq!(spec.categories, expected, "{aggregate} {color}");
    }
}

/// The (x, y, color) domains of a mark drawn by its own parser, checked in both modes.
fn domains(json: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let spec = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(
        vegalite::parse(json, false).unwrap(),
        spec,
        "strict and lenient differ: {json}"
    );
    let colors = spec
        .series
        .iter()
        .map(|series| series.name.clone())
        .collect();
    match spec.kind {
        ChartKind::VegaRule(data) => (data.x_categories, data.y_categories, colors),
        ChartKind::VegaTick(data) => (data.x_categories, data.y_categories, colors),
        ChartKind::VegaBoxPlot(data) => (data.categories, Vec::new(), data.color_categories),
        ChartKind::ErrorMark(_) => (spec.categories, Vec::new(), colors),
        kind => panic!("unexpected chart kind {kind:?}"),
    }
}

/// Two samples per category and color, so that error marks have something to summarize.
const SAMPLES: &str = r#"{"values":[
  {"c":"b","g":"y","v":1,"w":2},{"c":"b","g":"y","v":9,"w":11},
  {"c":"c","g":"z","v":7,"w":9},{"c":"c","g":"z","v":8,"w":9},
  {"c":"a","g":"x","v":2,"w":4},{"c":"a","g":"x","v":2.5,"w":3}]}"#;

fn sampled(mark: &str, extra: &str, sort: &str) -> (Vec<String>, Vec<String>) {
    let (x, _, color) = domains(&format!(
        r#"{{"mark":"{mark}","data":{SAMPLES},"encoding":{{
          "x":{{"field":"c","type":"nominal"{sort}}},
          "y":{{"field":"v","type":"quantitative"}}{extra},
          "color":{{"field":"g","type":"nominal"{sort}}}}}}}"#
    ));
    (x, color)
}

#[test]
fn every_mark_sorts_its_categories_and_colors() {
    for (mark, extra) in [
        ("rule", r#","y2":{"field":"w"}"#),
        ("bar", r#","y2":{"field":"w"}"#),
        ("tick", ""),
        ("errorbar", ""),
        ("errorband", ""),
        ("errorbar", r#","y2":{"field":"w"}"#),
        ("boxplot", ""),
    ] {
        for (sort, x, color) in [
            ("", ["a", "b", "c"], ["x", "y", "z"]),
            (r#","sort":"descending""#, ["c", "b", "a"], ["z", "y", "x"]),
            (r#","sort":null"#, ["b", "c", "a"], ["y", "z", "x"]),
            (r#","sort":["c","z"]"#, ["c", "b", "a"], ["z", "y", "x"]),
        ] {
            assert_eq!(
                sampled(mark, extra, sort),
                (
                    x.map(String::from).to_vec(),
                    color.map(String::from).to_vec()
                ),
                "{mark} {extra} {sort}"
            );
        }
    }
}

#[test]
fn a_ranged_area_sorts_its_categories() {
    let (x, _, color) = domains(
        r#"{"mark":"area","data":{"values":[
            {"c":"b","g":"y","lo":1,"hi":2},{"c":"a","g":"y","lo":2,"hi":3},
            {"c":"b","g":"x","lo":4,"hi":5},{"c":"a","g":"x","lo":3,"hi":6}]},
          "encoding":{"x":{"field":"c","type":"nominal"},
            "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"},
            "color":{"field":"g","type":"nominal","sort":"descending"}}}"#,
    );
    assert_eq!(x, ["a", "b"]);
    assert_eq!(color, ["y", "x"]);
}

#[test]
fn error_marks_sort_by_the_ranges_they_draw() {
    // b spans 5 ± 4, c 7.5 ± 0.5 and a 2.25 ± 0.25.
    let by_y = r#","sort":"y""#;
    for mark in ["errorbar", "errorband"] {
        assert_eq!(sampled(mark, "", by_y).0, ["b", "a", "c"]);
        assert_eq!(sampled(mark, "", by_y).1, ["y", "x", "z"]);
        // The measure's own field is gone after the aggregation: data order.
        let raw = r#","sort":{"field":"v","op":"max"}"#;
        assert_eq!(sampled(mark, "", raw).0, ["b", "c", "a"]);
        let lower = r#","sort":{"field":"lower_v","op":"min","order":"descending"}"#;
        assert_eq!(sampled(mark, "", lower).0, ["c", "a", "b"]);
    }
}

#[test]
fn boxplots_sort_values_by_their_outliers_only() {
    // Only c and a have an outlier, 50 and -40; b has none.
    let boxplot = |extent: &str, sort: &str| {
        domains(&format!(
            r#"{{"mark":{{"type":"boxplot"{extent}}},"data":{{"values":[
              {{"c":"b","v":1}},{{"c":"b","v":2}},{{"c":"b","v":3}},
              {{"c":"c","v":1}},{{"c":"c","v":2}},{{"c":"c","v":3}},{{"c":"c","v":2}},{{"c":"c","v":50}},
              {{"c":"a","v":2}},{{"c":"a","v":2}},{{"c":"a","v":3}},{{"c":"a","v":2}},{{"c":"a","v":1}},{{"c":"a","v":-40}}]}},
              "encoding":{{"x":{{"field":"c","type":"nominal","sort":{sort}}},
                "y":{{"field":"v","type":"quantitative"}}}}}}"#
        ))
        .0
    };
    let min_max = r#","extent":"min-max""#;
    for (sort, tukey, whole) in [
        // Data order starts with the outlier table.
        ("null", ["c", "a", "b"], ["b", "c", "a"]),
        (r#"["c"]"#, ["c", "a", "b"], ["c", "b", "a"]),
        (
            r#"{"field":"v","op":"max","order":"descending"}"#,
            ["c", "a", "b"],
            ["b", "c", "a"],
        ),
        (
            r#"{"field":"v","op":"min"}"#,
            ["b", "a", "c"],
            ["b", "c", "a"],
        ),
        (
            r#"{"op":"count","order":"descending"}"#,
            ["c", "a", "b"],
            ["b", "c", "a"],
        ),
        // The layers disagree on the measure's field, or cannot share the aggregate.
        (r#""-y""#, ["a", "b", "c"], ["a", "b", "c"]),
        (
            r#"{"field":"v","op":"mean"}"#,
            ["a", "b", "c"],
            ["b", "c", "a"],
        ),
    ] {
        assert_eq!(boxplot("", sort), tukey, "{sort}");
        assert_eq!(boxplot(min_max, sort), whole, "min-max {sort}");
    }
}

#[test]
fn a_ranged_channel_sorts_the_labels_of_both_endpoints() {
    let data =
        r#"{"values":[{"a":"C","b":"A","v":1},{"a":"B","b":"E","v":2},{"a":"D","b":"B","v":3}]}"#;
    for (sort, expected) in [
        ("", ["A", "B", "C", "D", "E"]),
        (r#","sort":null"#, ["C", "B", "D", "A", "E"]),
        // Secondary labels rank by the primary labels of their records.
        (r#","sort":"descending""#, ["D", "C", "A", "B", "E"]),
        (r#","sort":["E","B"]"#, ["B", "E", "C", "D", "A"]),
        (
            r#","sort":{"field":"v","op":"min","order":"descending"}"#,
            ["D", "B", "E", "C", "A"],
        ),
    ] {
        for mark in ["rule", "bar", "rect"] {
            let (x, y, _) = domains(&format!(
                r#"{{"mark":"{mark}","data":{data},"encoding":{{
                  "x":{{"field":"a","type":"nominal"{sort}}},"x2":{{"field":"b"}},
                  "y":{{"field":"v","type":"nominal"}}}}}}"#
            ));
            assert_eq!(x, expected, "{mark} {sort}");
            assert_eq!(y, ["1", "2", "3"]);
        }
    }
}

#[test]
fn numeric_categories_sort_numerically_on_every_mark() {
    for mark in ["tick", "boxplot", "errorbar"] {
        let (x, _, color) = domains(&format!(
            r#"{{"mark":"{mark}","data":{{"values":[
              {{"c":10,"v":1}},{{"c":10,"v":2}},{{"c":9,"v":3}},{{"c":9,"v":5}},
              {{"c":100,"v":2}},{{"c":100,"v":7}}]}},
              "encoding":{{"x":{{"field":"c","type":"ordinal"}},
                "y":{{"field":"v","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal"}}}}}}"#
        ));
        assert_eq!(x, ["9", "10", "100"], "{mark}");
        assert_eq!(color, ["9", "10", "100"], "{mark}");
    }
}

#[test]
fn a_continuous_channel_only_sorts_by_direction() {
    for mark in ["tick", "rule", "errorbar", "boxplot"] {
        let json = |sort: &str| {
            format!(
                r#"{{"mark":"{mark}","data":{SAMPLES},"encoding":{{
                  "x":{{"field":"c","type":"nominal"}},
                  "y":{{"field":"v","type":"quantitative","sort":{sort}}}}}}}"#
            )
        };
        assert!(
            vegalite::parse(&json(r#""ascending""#), true).is_ok(),
            "{mark}"
        );
        // The parts of a composite mark do not get the `sort` of their channel.
        let descending = vegalite::parse(&json(r#""descending""#), true);
        if matches!(mark, "tick" | "rule") {
            assert!(descending.unwrap().y_axis.ticks.reverse, "{mark}");
        } else {
            let error = descending.unwrap_err();
            assert!(error.contains("encoding.y.sort"), "{mark}: {error}");
        }
        let error = vegalite::parse(&json(r#""x""#), true).unwrap_err();
        assert!(error.contains("encoding.y.sort"), "{mark}: {error}");
    }
}

#[test]
fn a_composition_wrapper_keeps_sorted_tick_and_composite_colors() {
    for mark in ["tick", "errorbar", "boxplot"] {
        for sort in [
            "",
            r#","sort":"descending""#,
            r#","sort":"y""#,
            r#","sort":null"#,
        ] {
            assert_wrapper_keeps_fills(&format!(
                r#"{{"mark":"{mark}","data":{SAMPLES},"encoding":{{
                  "x":{{"field":"c","type":"nominal"}},
                  "y":{{"field":"v","type":"quantitative"}},
                  "color":{{"field":"g","type":"nominal"{sort}}}}}}}"#
            ));
        }
    }
}

/// b has no outlier; c and a have one each. `d` repeats the group in another order.
const OUTLIERS: &str = r#"{"values":[
  {"c":"b","v":1,"d":"m"},{"c":"b","v":2,"d":"m"},{"c":"b","v":3,"d":"m"},
  {"c":"c","v":0,"d":"i"},{"c":"c","v":0,"d":"i"},{"c":"c","v":0,"d":"i"},
  {"c":"c","v":0,"d":"i"},{"c":"c","v":100,"d":"i"},
  {"c":"a","v":0,"d":"k"},{"c":"a","v":0,"d":"k"},{"c":"a","v":0,"d":"k"},
  {"c":"a","v":0,"d":"k"},{"c":"a","v":50,"d":"k"}]}"#;

#[test]
fn hidden_boxplot_outliers_do_not_take_part_in_the_sort() {
    let boxplot = |channel: &str, sort: &str| {
        let sorted = format!(r#"{{"field":"c","type":"nominal","sort":{sort}}}"#);
        let x = if channel == "x" {
            &sorted
        } else {
            r#"{"field":"c","type":"nominal"}"#
        };
        let color = if channel == "color" {
            format!(r#","color":{sorted}"#)
        } else {
            String::new()
        };
        let (x, _, color) = domains(&format!(
            r#"{{"mark":{{"type":"boxplot","outliers":false}},"data":{OUTLIERS},
              "encoding":{{"x":{x},"y":{{"field":"v","type":"quantitative"}}{color}}}}}"#
        ));
        if channel == "x" { x } else { color }
    };
    for channel in ["x", "color"] {
        assert_eq!(boxplot(channel, "null"), ["b", "c", "a"], "{channel}");
        assert_eq!(boxplot(channel, r#"{"op":"count"}"#), ["b", "c", "a"]);
    }
    // Whiskers and boxes have a table each on the position scale; the colors have one.
    let median = r#"{"field":"d","op":"median"}"#;
    assert_eq!(boxplot("x", median), ["a", "b", "c"]);
    assert_eq!(boxplot("color", median), ["b", "c", "a"]);
}

#[test]
fn boxplots_sort_by_a_detail_field() {
    for extent in ["", r#","extent":"min-max""#] {
        let json = format!(
            r#"{{"mark":{{"type":"boxplot"{extent}}},"data":{OUTLIERS},"encoding":{{
              "x":{{"field":"c","type":"nominal","sort":{{"field":"d","op":"min"}}}},
              "y":{{"field":"v","type":"quantitative"}},"detail":{{"field":"d"}}}}}}"#
        );
        assert_eq!(domains(&json).0, ["c", "a", "b"], "{extent}");
    }
}

#[test]
fn boxplots_sort_small_numbers() {
    let json = r#"{"mark":"boxplot","data":{"values":[
          {"c":1e-7,"v":1},{"c":2,"v":1},{"c":1e-8,"v":2}]},"encoding":{
          "x":{"field":"c","type":"nominal"},"y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(domains(json).0, ["1e-8", "1e-7", "2"]);
}

#[test]
fn error_mark_colors_sort_by_a_continuous_position() {
    for (kind, positions) in [
        ("quantitative", ["2", "1", "3"]),
        (
            "temporal",
            [
                r#""2024-02-01T00:00:00Z""#,
                r#""2024-01-01T00:00:00Z""#,
                r#""2024-03-01T00:00:00Z""#,
            ],
        ),
    ] {
        let rows: Vec<String> = ["a", "b", "c"]
            .iter()
            .zip(positions)
            .flat_map(|(c, x)| [1, 3].map(|v| format!(r#"{{"c":"{c}","x":{x},"v":{v}}}"#)))
            .collect();
        let colors = |sort: &str| {
            domains(&format!(
                r#"{{"mark":{{"type":"errorbar","orient":"vertical","extent":"stdev"}},
                  "data":{{"values":[{}]}},"encoding":{{"x":{{"field":"x","type":"{kind}"}},
                  "y":{{"field":"v","type":"quantitative"}},
                  "color":{{"field":"c","type":"nominal","sort":"{sort}"}}}}}}"#,
                rows.join(",")
            ))
            .2
        };
        assert_eq!(colors("x"), ["b", "a", "c"], "{kind}");
        assert_eq!(colors("-x"), ["c", "a", "b"], "{kind}");
    }
}

#[test]
fn a_composition_wrapper_keeps_a_boxplots_unsorted_colors() {
    for sort in ["null", r#"["a"]"#] {
        let unit = format!(
            r#"{{"mark":"boxplot","data":{OUTLIERS},"encoding":{{
              "x":{{"field":"c","type":"nominal"}},"y":{{"field":"v","type":"quantitative"}},
              "color":{{"field":"c","type":"nominal","sort":{sort}}}}}}}"#
        );
        let alone = domains(&unit).2;
        let spec = vegalite::parse(&format!(r#"{{"hconcat":[{unit}]}}"#), true).expect("parses");
        let ChartKind::VegaComposition(root) = &spec.kind else {
            panic!("expected a composition");
        };
        let fulgur_chart::ir::VegaCompositionNode::Concat(concat) = root.as_ref() else {
            panic!("expected an hconcat");
        };
        let fulgur_chart::ir::VegaCompositionNode::Unit(leaf) = &concat.children[0] else {
            panic!("expected a unit");
        };
        assert_eq!(
            leaf.scales.color,
            Some(fulgur_chart::ir::VegaScaleDomain::Categories(alone)),
            "{sort}"
        );
    }
}

#[test]
fn composed_error_marks_rank_colors_under_the_callers_limits() {
    let limits = fulgur_chart::guard::InputLimits {
        max_series: 1_001,
        ..Default::default()
    };
    // The first color has the lowest lower end (85.9) but the highest values.
    let rows: Vec<String> = (0..1_001)
        .map(|index| {
            let (low, high) = if index == 0 { (90, 110) } else { (88, 88) };
            format!(r#"{{"g":"g{index:04}","v":{high}}},{{"g":"g{index:04}","v":{low}}}"#)
        })
        .rev()
        .collect();
    let json = format!(
        r#"{{"hconcat":[{{"mark":{{"type":"errorbar","extent":"stdev"}},"data":{{"values":[{}]}},
          "encoding":{{"y":{{"field":"v","type":"quantitative"}},
          "color":{{"field":"g","type":"nominal","sort":"-y"}}}}}}]}}"#,
        rows.join(",")
    );
    let spec = vegalite::parse_with_limits(&json, true, &limits).expect("parses");
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("expected a composition");
    };
    let fulgur_chart::ir::VegaCompositionNode::Concat(concat) = root.as_ref() else {
        panic!("expected an hconcat");
    };
    let fulgur_chart::ir::VegaCompositionNode::Unit(leaf) = &concat.children[0] else {
        panic!("expected a unit");
    };
    let Some(fulgur_chart::ir::VegaScaleDomain::Categories(colors)) = &leaf.scales.color else {
        panic!("expected color categories");
    };
    let names: Vec<&String> = leaf.spec.series.iter().map(|series| &series.name).collect();
    assert_eq!(colors.iter().collect::<Vec<_>>(), names);
}

#[test]
fn boxplots_rank_by_the_tables_they_draw() {
    let categories = |mark: &str, sort: &str| {
        let json = format!(
            r#"{{"mark":{{"type":"boxplot",{mark}}},"data":{{"values":[
              {{"c":"b","d":1,"v":10}},{{"c":"a","d":2,"v":1}}]}},
              "encoding":{{"x":{{"field":"c","type":"nominal","sort":{sort}}},
                "y":{{"field":"v","type":"quantitative"}},
                "detail":{{"field":"d","type":"nominal"}}}}}}"#
        );
        vegalite::parse(&json, true).unwrap().categories.concat()
    };
    // `mean` cannot rank several tables, so it only holds once the box has the scale alone.
    let mean = r#"{"field":"d","op":"mean"}"#;
    for (mark, expected) in [
        (r#""rule":false,"ticks":false,"outliers":false"#, "ba"),
        (r#""ticks":false,"outliers":false"#, "ab"),
        (r#""rule":false,"ticks":false"#, "ab"),
        (r#""box":false,"median":false,"outliers":false"#, "ba"),
        (r#""box":false,"outliers":false"#, "ab"),
        (r#""extent":"min-max""#, "ba"),
    ] {
        assert_eq!(categories(mark, mean), expected, "{mark}");
    }
    // The tables hold the fields derived from the measure, not the measure itself.
    for field in ["lower_box_v", "upper_box_v", "mid_box_v", "lower_whisker_v"] {
        let sort = |order: &str| format!(r#"{{"field":"{field}","op":"min","order":"{order}"}}"#);
        for extent in [r#""extent":"min-max""#, r#""extent":1.5"#] {
            assert_eq!(categories(extent, &sort("ascending")), "ab", "{field}");
            assert_eq!(categories(extent, &sort("descending")), "ba", "{field}");
        }
    }
    let measure = r#"{"field":"v","op":"min"}"#;
    assert_eq!(categories(r#""extent":"min-max""#, measure), "ba");
    // A sort by encoding needs a single layer: the others encode other fields.
    for (mark, expected) in [
        (r#""rule":false,"ticks":false,"outliers":false"#, "ab"),
        (
            r#""rule":false,"ticks":false,"outliers":false,"box":false"#,
            "ba",
        ),
        (
            r#""rule":false,"ticks":false,"outliers":false,"median":false"#,
            "ba",
        ),
        (r#""rule":false,"extent":"min-max","median":false"#, "ba"),
        (
            r#""ticks":true,"rule":false,"extent":"min-max","median":false"#,
            "ab",
        ),
    ] {
        assert_eq!(categories(mark, r#""-y""#), expected, "{mark}");
    }
}

#[test]
fn groups_without_whiskers_count_once() {
    // No value of `a` lies within its quartiles, so it only has a box.
    let json = r#"{"mark":{"type":"boxplot","extent":0,"outliers":false},
      "data":{"values":[{"c":"b","v":0},{"c":"a","v":0},{"c":"a","v":10}]},
      "encoding":{"x":{"field":"c","type":"nominal","sort":{"op":"count","order":"descending"}},
        "y":{"field":"v","type":"quantitative"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, ["b", "a"]);
    let ascending = json.replace("descending", "ascending");
    let spec = vegalite::parse(&ascending, true).unwrap();
    assert_eq!(spec.categories, ["a", "b"]);
}

#[test]
fn ranged_scales_only_sort_by_shared_ops() {
    let labels = |x2: &str, sort: &str| {
        let json = format!(
            r#"{{"mark":"rule","data":{{"values":[
              {{"a":"C","b":"A","v":1}},{{"a":"B","b":"D","v":2}}]}},
              "encoding":{{"x":{{"field":"a","type":"nominal","sort":{sort}}},{x2}
                "y":{{"field":"v","type":"quantitative"}}}}}}"#
        );
        let ChartKind::VegaRule(rule) = vegalite::parse(&json, true).unwrap().kind else {
            panic!("expected a rule");
        };
        rule.x_categories.concat()
    };
    let mean = r#"{"field":"v","op":"mean"}"#;
    let min = r#"{"field":"v","op":"min"}"#;
    // The scale unions the fields of both endpoints, even if they are the same.
    for (x2, by_mean, by_min) in [
        ("", "CB", "CB"),
        (r#""x2":{"field":"a"},"#, "BC", "CB"),
        (r#""x2":{"field":"b"},"#, "ABCD", "CABD"),
    ] {
        assert_eq!(labels(x2, mean), by_mean, "{x2}");
        assert_eq!(labels(x2, min), by_min, "{x2}");
    }
}

#[test]
fn grouped_bars_sum_the_measure_they_sort_by() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"a","g":"p","v":2},{"c":"a","g":"q","v":3},{"c":"b","g":"p","v":4}]},
      "encoding":{"x":{"field":"c","type":"nominal","sort":"-y"},
        "y":{"field":"v","type":"quantitative"},"xOffset":{"field":"g","type":"nominal"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, ["a", "b"]);
}

#[test]
fn stacks_sum_any_measure_they_sort_by() {
    let categories = |mark: &str, y: &str, sort: &str| {
        let json = format!(
            r#"{{"mark":"{mark}","data":{{"values":[
              {{"c":"a","v":2,"w":2}},{{"c":"a","v":3,"w":3}},{{"c":"b","v":4,"w":4}}]}},
              "encoding":{{"x":{{"field":"c","type":"nominal","sort":{sort}}},
                "y":{{"field":"v","type":"quantitative"{y}}}}}}}"#
        );
        let spec = vegalite::parse(&json, true).unwrap();
        // Overlaid bars have a rectangle for each record.
        match spec.kind {
            ChartKind::VegaRule(rule) => rule.x_categories.concat(),
            _ => spec.categories.concat(),
        }
    };
    for mark in ["bar", "area"] {
        // Sums: a = 5, b = 4. Minimums: a = 2, b = 4.
        assert_eq!(
            categories(mark, "", r#"{"field":"w","order":"descending"}"#),
            "ab"
        );
        assert_eq!(categories(mark, "", r#"{"field":"w"}"#), "ba");
        assert_eq!(categories(mark, "", r#""-y""#), "ab");
        assert_eq!(categories(mark, r#","stack":null"#, r#""-y""#), "ba");
    }
}

#[test]
fn offset_and_color_sorts_match_by_the_op_that_draws_them() {
    let parse = |y: &str, op: &str| {
        let json = format!(
            r#"{{"mark":"bar","data":{{"values":[
              {{"c":"a","g":"p","v":2}},{{"c":"b","g":"p","v":3}},{{"c":"a","g":"q","v":4}}]}},
              "encoding":{{"x":{{"field":"c","type":"nominal"}},
                "y":{{"field":"v","type":"quantitative"{y}}},
                "xOffset":{{"field":"g","type":"nominal","sort":"-y"}},
                "color":{{"field":"g","type":"nominal",
                  "sort":{{"field":"v","op":"{op}","order":"descending"}}}}}}}}"#
        );
        vegalite::parse(&json, true).map(|spec| series_names(&spec).concat())
    };
    // Sums: p = 5, q = 4. Minimums: p = 2, q = 4.
    assert_eq!(parse("", "sum").unwrap(), "pq");
    assert!(parse("", "min").unwrap_err().contains("xOffset.sort"));
    assert_eq!(parse(r#","stack":null"#, "min").unwrap(), "qp");
    assert!(
        parse(r#","stack":null"#, "sum")
            .unwrap_err()
            .contains("xOffset.sort")
    );
}

#[test]
fn error_marks_sort_dates_that_also_color_them() {
    for mark in ["errorbar", "errorband"] {
        let colors = |sort: &str| {
            domains(&format!(
                r#"{{"mark":"{mark}","data":{{"values":[
                  {{"d":"2024-01-01","v":1}},{{"d":"2024-01-01","v":2}},
                  {{"d":"2024-02-01","v":8}},{{"d":"2024-02-01","v":9}}]}},
                  "encoding":{{"x":{{"field":"d","type":"temporal"}},
                    "y":{{"field":"v","type":"quantitative"}},
                    "color":{{"field":"d","type":"nominal","sort":{sort}}}}}}}"#
            ))
            .2
        };
        let by_date = r#"{"field":"d","op":"min","order":"descending"}"#;
        for sort in [r#""-y""#, r#""-x""#, by_date] {
            assert_eq!(colors(sort), ["2024-02-01", "2024-01-01"], "{mark} {sort}");
        }
        assert_eq!(colors(r#""y""#), ["2024-01-01", "2024-02-01"], "{mark}");
    }
}

#[test]
fn aggregated_ranged_bars_sort_the_labels_of_both_endpoints() {
    let labels = |sort: &str| {
        let json = format!(
            r#"{{"mark":"bar","data":{{"values":[
              {{"a":"C","b":"A","v":1}},{{"a":"B","b":"D","v":2}},
              {{"a":"A","b":"D","v":5}},{{"a":"C","b":"A","v":7}}]}},
              "encoding":{{"x":{{"field":"a","type":"nominal","sort":{sort}}},"x2":{{"field":"b"}},
                "y":{{"aggregate":"count","type":"quantitative"}}}}}}"#
        );
        let ChartKind::VegaRule(bars) = vegalite::parse(&json, true).unwrap().kind else {
            panic!("expected ranged bars");
        };
        bars.x_categories.concat()
    };
    // Layers of the same bars share the order that one of them has.
    let shared = |sort: &str| {
        let bar = format!(
            r#"{{"mark":"bar","encoding":{{"x":{{"field":"a","type":"nominal","sort":{sort}}},
              "x2":{{"field":"b"}},"y":{{"aggregate":"count","type":"quantitative"}}}}}}"#
        );
        let json = format!(
            r#"{{"data":{{"values":[{{"a":"C","b":"A","v":1}},{{"a":"B","b":"D","v":2}},
              {{"a":"A","b":"D","v":5}},{{"a":"C","b":"A","v":7}}]}},"layer":[{bar},{bar}]}}"#
        );
        shared_categories(&json, "x").replace(' ', "")
    };
    // Only `count`, `min` and `max` can sort both fields. A label that only ends bars has
    // no `v`, because the bars are drawn from the aggregated table.
    for (sort, expected) in [
        (r#"{"field":"v","op":"mean"}"#, "ABCD"),
        (r#"{"field":"v","op":"sum","order":"descending"}"#, "ABCD"),
        (r#"{"field":"v","op":"max"}"#, "DBAC"),
        (r#"{"field":"v","op":"max","order":"descending"}"#, "CABD"),
        (r#"{"op":"count"}"#, "BCAD"),
    ] {
        assert_eq!(labels(sort), expected, "{sort}");
        assert_eq!(shared(sort), expected, "{sort}");
    }
    // The second end has no place in a listed order either.
    assert_eq!(shared(r#"["C","B","D"]"#), "DCBA");
}

#[test]
fn boxplots_sort_by_the_encodings_their_layers_share() {
    let orders = |mark: &str, x_sort: &str, color_sort: &str| {
        let (x, _, color) = domains(&format!(
            r#"{{"mark":{{"type":"boxplot"{mark}}},"data":{{"values":[
              {{"c":"A","g":"z","s":5,"o":0.5,"v":1}},{{"c":"B","g":"a","s":4,"o":0.4,"v":3}},
              {{"c":"C","g":"m","s":9,"o":0.9,"v":0}}]}},
              "encoding":{{"x":{{"field":"c","type":"nominal","sort":"{x_sort}"}},
                "y":{{"field":"v","type":"quantitative"}},
                "color":{{"field":"g","type":"nominal","sort":"{color_sort}"}},
                "size":{{"field":"s","type":"quantitative"}},
                "opacity":{{"field":"o","type":"quantitative"}}}}}}"#
        ));
        (x.concat(), color.concat())
    };
    let boxes = r#","rule":false,"ticks":false,"outliers":false"#;
    let min_max = r#","extent":"min-max""#;
    // Every layer has the opacity, the whiskers have no color and only the boxes and
    // medians have the size.
    for (mark, by, x, color) in [
        (boxes, "color", "BCA", "amz"),
        (boxes, "size", "BAC", "azm"),
        ("", "opacity", "BAC", "azm"),
        ("", "size", "ABC", "amz"),
        ("", "color", "ABC", "amz"),
        (min_max, "size", "ABC", "azm"),
    ] {
        let color_by = if by == "color" { "ascending" } else { by };
        let expected = (x.to_owned(), color.to_owned());
        assert_eq!(orders(mark, by, color_by), expected, "{mark} {by}");
    }
}

#[test]
fn ranged_area_colors_keep_their_calendar_order() {
    let data = r#"{"values":[
      {"t":"2024-01-01","m":"2024-02-01","lo":1,"hi":2},
      {"t":"2024-01-02","m":"2024-02-01","lo":2,"hi":3},
      {"t":"2024-01-01","m":"2024-04-01","lo":3,"hi":5},
      {"t":"2024-01-02","m":"2024-04-01","lo":4,"hi":6}]}"#;
    let encoding = r#"{"x":{"field":"t","type":"temporal"},
      "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"},
      "color":{"field":"m","type":"ordinal","timeUnit":"month"}}"#;
    let unit = format!(r#"{{"mark":"area","data":{data},"encoding":{encoding}}}"#);
    assert_eq!(domains(&unit).2, ["Feb", "Apr"]);
    // A layer that inherits `y2` is a ranged area too.
    let layer = format!(r#"{{"data":{data},"encoding":{encoding},"layer":[{{"mark":"area"}}]}}"#);
    let spec = vegalite::parse(&layer, true).unwrap();
    assert!(format!("{:?}", spec.kind).contains(r#"color: Some(Categories(["Feb", "Apr"]))"#));
}

#[test]
fn boolean_sort_fields_rank_false_before_true() {
    for mark in ["tick", "rule"] {
        for op in ["min", "max", "sum", "mean", "median"] {
            let labels = |order: &str| {
                domains(&format!(
                    r#"{{"mark":"{mark}","data":{{"values":[
                      {{"c":"B","f":true,"v":1}},{{"c":"A","f":false,"v":2}}]}},
                      "encoding":{{"x":{{"field":"c","type":"nominal",
                          "sort":{{"field":"f","op":"{op}","order":{order}}}}},
                        "y":{{"field":"v","type":"quantitative"}}}}}}"#
                ))
                .0
                .concat()
            };
            assert_eq!(labels(r#""ascending""#), "AB", "{mark} {op}");
            // A null order does not turn the sort off.
            assert_eq!(labels("null"), "AB", "{mark} {op}");
            assert_eq!(labels(r#""descending""#), "BA", "{mark} {op}");
        }
    }
}

#[test]
fn sort_objects_without_a_field_keep_the_data_order() {
    for sort in [
        r#"{"order":null}"#,
        r#"{"order":"descending"}"#,
        r#"{"op":"min"}"#,
        "{}",
    ] {
        let spec = bar(&format!(r#","sort":{sort}"#), "");
        let unsorted = bar(r#","sort":null"#, "");
        assert_eq!(spec.categories, unsorted.categories, "{sort}");
    }
}

#[test]
fn data_named_like_internal_keys_sorts_like_any_other() {
    let json = r#"{"mark":"bar","data":{"values":[
        {"c":"b","v":1},{"c":"__fulgur_resolved","v":2},{"c":"a","v":3}]},
      "encoding":{"x":{"field":"c","type":"nominal","sort":["__fulgur_resolved","a"]},
        "y":{"field":"v","type":"quantitative"}}}"#;
    let spec = vegalite::parse(json, true).unwrap();
    assert_eq!(spec.categories, ["__fulgur_resolved", "a", "b"]);

    let json = r#"{"mark":"errorbar","data":{"values":[
        {"__fulgur_color_label":"A","lo":20,"hi":21},
        {"__fulgur_color_label":"B","lo":10,"hi":11}]},
      "encoding":{"x":{"field":"__fulgur_color_label","type":"nominal","sort":"y"},
        "y":{"field":"lo","type":"quantitative"},"y2":{"field":"hi"}}}"#;
    assert_eq!(domains(json).0, ["B", "A"]);
}

/// The leaves of a composition, left to right.
fn leaves(json: &str) -> Vec<fulgur_chart::ir::VegaCompositionLeaf> {
    use fulgur_chart::ir::VegaCompositionNode;
    fn collect(
        node: &VegaCompositionNode,
        output: &mut Vec<fulgur_chart::ir::VegaCompositionLeaf>,
    ) {
        match node {
            VegaCompositionNode::Unit(leaf) => output.push(leaf.as_ref().clone()),
            VegaCompositionNode::Layer(layer) => {
                layer
                    .children
                    .iter()
                    .for_each(|child| collect(child, output));
            }
            VegaCompositionNode::Concat(concat) => {
                concat
                    .children
                    .iter()
                    .for_each(|child| collect(child, output));
            }
        }
    }
    let spec = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    let ChartKind::VegaComposition(root) = &spec.kind else {
        panic!("expected a composition: {json}");
    };
    let mut output = Vec::new();
    collect(root, &mut output);
    output
}

/// The categories every leaf of `json` agrees on for `channel`, joined.
fn shared_categories(json: &str, channel: &str) -> String {
    let mut domains: Vec<String> = leaves(json)
        .into_iter()
        .map(|leaf| {
            let domain = if channel == "x" {
                leaf.scales.x
            } else {
                leaf.scales.color
            };
            let Some(fulgur_chart::ir::VegaScaleDomain::Categories(labels)) = domain else {
                panic!("expected categories: {json}");
            };
            labels.join(" ")
        })
        .collect();
    domains.dedup();
    assert_eq!(domains.len(), 1, "{domains:?} {json}");
    domains.remove(0)
}

const LEFT: &str = r#"{"values":[
  {"c":"b","v":3,"w":1},{"c":"c","v":5,"w":2},{"c":"b","v":2,"w":9}]}"#;
const RIGHT: &str = r#"{"values":[
  {"c":"a","v":4,"w":3},{"c":"b","v":6,"w":1},{"c":"a","v":1,"w":7},{"c":"a","v":1,"w":1}]}"#;
const BOTH: &str = r#"{"values":[
  {"c":"b","v":3,"w":1},{"c":"c","v":5,"w":2},{"c":"b","v":2,"w":9},
  {"c":"a","v":4,"w":3},{"c":"b","v":6,"w":1},{"c":"a","v":1,"w":7}]}"#;

fn sorted_view(mark: &str, data: &str, channel: &str, sort: &str) -> String {
    let sort = if sort.is_empty() {
        String::new()
    } else {
        format!(r#","sort":{sort}"#)
    };
    let sorted = format!(r#"{{"field":"c","type":"nominal"{sort}}}"#);
    let encoding = if channel == "x" {
        format!(r#""x":{sorted}"#)
    } else {
        format!(r#""x":{{"field":"c","type":"nominal"}},"color":{sorted}"#)
    };
    format!(
        r#"{{"mark":"{mark}","data":{data},"encoding":{{{encoding},
          "y":{{"field":"v","type":"quantitative"}}}}}}"#
    )
}

const MAX_W: &str = r#"{"field":"w","op":"max"}"#;

#[test]
fn views_sharing_a_scale_sort_the_union_of_their_categories() {
    // Every expected order is Vega-Lite 6.5's.
    for (left, right, expected) in [
        ("", "", "a b c"),
        (r#""descending""#, r#""descending""#, "c b a"),
        ("null", "null", "b c a"),
        (r#"["c","a"]"#, r#"["c","a"]"#, "c a b"),
        (MAX_W, MAX_W, "c a b"),
        (
            r#"{"op":"count","order":"descending"}"#,
            r#"{"op":"count","order":"descending"}"#,
            "b a c",
        ),
        // A union drops the ops it cannot combine.
        (
            r#"{"field":"w","op":"mean"}"#,
            r#"{"field":"w","op":"mean"}"#,
            "a b c",
        ),
        // `null` leaves the order to the other view; any other disagreement is ascending.
        ("null", "", "a b c"),
        ("null", r#""descending""#, "c b a"),
        ("", r#""descending""#, "a b c"),
        (MAX_W, r#"["c"]"#, "a b c"),
        // Two lists on one field share a rank column.
        (r#"["c","a"]"#, r#"["a","b"]"#, "c a b"),
        // The same sort, spelled out.
        (
            r#"{"field":"c","op":"min","order":"descending"}"#,
            r#""descending""#,
            "c b a",
        ),
    ] {
        for marks in [["bar", "point"], ["tick", "line"]] {
            let json = format!(
                r#"{{"layer":[{},{}]}}"#,
                sorted_view(marks[0], LEFT, "x", left),
                sorted_view(marks[1], RIGHT, "x", right)
            );
            assert_eq!(shared_categories(&json, "x"), expected, "{left} {right}");
        }
        let concat = format!(
            r#"{{"resolve":{{"scale":{{"x":"shared"}}}},"vconcat":[{},{}]}}"#,
            sorted_view("bar", LEFT, "x", left),
            sorted_view("point", RIGHT, "x", right)
        );
        assert_eq!(shared_categories(&concat, "x"), expected, "{left} {right}");
        let colors = format!(
            r#"{{"hconcat":[{},{{"layer":[{}]}}]}}"#,
            sorted_view("bar", LEFT, "color", left),
            sorted_view("point", RIGHT, "color", right)
        );
        assert_eq!(
            shared_categories(&colors, "color"),
            expected,
            "{left} {right}"
        );
    }
}

#[test]
fn views_of_one_table_keep_any_sort_they_agree_on() {
    let layer = |first: &str, second: &str| {
        let json = format!(
            r#"{{"layer":[{},{}]}}"#,
            sorted_view("tick", BOTH, "x", first),
            sorted_view("point", BOTH, "x", second)
        );
        shared_categories(&json, "x")
    };
    let mean = r#"{"field":"w","op":"mean"}"#;
    assert_eq!(layer(mean, mean), "c b a");
    assert_eq!(layer(r#""-y""#, r#""-y""#), "c b a");
    // The one op that is not `min` wins over the others.
    assert_eq!(layer(mean, r#""descending""#), "c b a");
    // `null` reads the table the mark draws instead of the records.
    assert_eq!(layer(mean, "null"), "a b c");
}

#[test]
fn an_aggregated_layer_ranks_by_its_records() {
    let json = format!(
        r#"{{"data":{BOTH},"encoding":{{"x":{{"field":"c","type":"nominal","sort":{MAX_W}}}}},
          "layer":[
            {{"mark":"bar","encoding":{{"y":{{"aggregate":"sum","field":"v","type":"quantitative"}}}}}},
            {{"mark":"point","encoding":{{"y":{{"field":"v","type":"quantitative"}}}}}}]}}"#
    );
    assert_eq!(shared_categories(&json, "x"), "c a b");
}

#[test]
fn numbers_of_several_views_sort_numerically() {
    let view = |values: &str| {
        format!(
            r#"{{"mark":"bar","data":{{"values":[{values}]}},"encoding":{{
              "x":{{"field":"n","type":"ordinal"}},"y":{{"field":"v","type":"quantitative"}}}}}}"#
        )
    };
    let json = format!(
        r#"{{"layer":[{},{}]}}"#,
        view(r#"{"n":10,"v":1},{"n":9,"v":2}"#),
        view(r#"{"n":100,"v":1},{"n":2,"v":2}"#)
    );
    assert_eq!(shared_categories(&json, "x"), "2 9 10 100");
}

#[test]
fn time_units_of_several_views_sort_by_date() {
    let view = |field: &str, months: [&str; 2], sort: &str| {
        format!(
            r#"{{"mark":"tick","data":{{"values":[
              {{"{field}":"2024-{}-05T00:00:00","v":1}},{{"{field}":"2024-{}-05T00:00:00","v":2}}]}},
              "encoding":{{"x":{{"field":"{field}","timeUnit":"month","type":"ordinal"{sort}}},
              "y":{{"field":"v","type":"quantitative"}}}}}}"#,
            months[0], months[1]
        )
    };
    let descending = r#","sort":"descending""#;
    let unsorted = r#","sort":null"#;
    for (field, left, right, expected) in [
        ("t", "", "", "Jan Feb Apr Aug"),
        ("t", descending, descending, "Aug Apr Feb Jan"),
        ("t", unsorted, unsorted, "Aug Jan Apr Feb"),
        ("t", descending, "", "Jan Feb Apr Aug"),
        ("t", unsorted, "", "Jan Feb Apr Aug"),
        ("u", "", "", "Jan Feb Apr Aug"),
        // Two fields cannot share a descending order.
        ("u", descending, descending, "Jan Feb Apr Aug"),
    ] {
        let json = format!(
            r#"{{"layer":[{},{}]}}"#,
            view("t", ["08", "01"], left),
            view(field, ["04", "02"], right)
        );
        assert_eq!(shared_categories(&json, "x"), expected, "{left} {right}");
    }
}

#[test]
fn summary_marks_rank_the_union_by_their_summaries() {
    let layer = |first: &str, second: &str, sort: &str| {
        let doubled = |data: &str| data.replace(r#""w":"#, r#""v2":1,"w":"#);
        let json = format!(
            r#"{{"layer":[{},{}]}}"#,
            sorted_view(first, &doubled(PAIRS_LEFT), "x", sort),
            sorted_view(second, &doubled(PAIRS_RIGHT), "x", sort)
        );
        shared_categories(&json, "x")
    };
    const PAIRS_LEFT: &str = r#"{"values":[
      {"c":"b","v":3,"w":1},{"c":"b","v":4,"w":1},{"c":"c","v":5,"w":2},{"c":"c","v":6,"w":2}]}"#;
    const PAIRS_RIGHT: &str = r#"{"values":[
      {"c":"a","v":1,"w":3},{"c":"a","v":5,"w":3},{"c":"b","v":6,"w":1},{"c":"b","v":7,"w":1}]}"#;
    // The two marks rank by different measures: `lower_v` and `v`.
    assert_eq!(layer("errorbar", "bar", r#""-y""#), "a b c");
    assert_eq!(layer("errorbar", "errorbar", r#""-y""#), "c b a");
    assert_eq!(layer("boxplot", "point", ""), "a b c");
    assert_eq!(layer("errorband", "line", "null"), "b c a");
}

#[test]
fn error_marks_of_several_views_rank_by_the_axis_they_measure() {
    let layer = |orients: [&str; 2], sort: &str| {
        let view = |orient: &str| {
            format!(
                r#"{{"mark":{{"type":"errorbar","extent":"stdev","orient":"{orient}"}},"encoding":{{
                  "x":{{"field":"p","type":"quantitative"}},"y":{{"field":"q","type":"quantitative"}},
                  "color":{{"field":"c","type":"nominal","sort":"{sort}"}}}}}}"#
            )
        };
        let json = format!(
            r#"{{"data":{{"values":[
              {{"c":"a","p":8,"q":1}},{{"c":"a","p":9,"q":1}},{{"c":"b","p":2,"q":5}},{{"c":"b","p":3,"q":5}},
              {{"c":"c","p":5,"q":3}},{{"c":"c","p":6,"q":3}}]}},"layer":[{},{}]}}"#,
            view(orients[0]),
            view(orients[1])
        );
        shared_categories(&json, "color")
    };
    assert_eq!(layer(["horizontal"; 2], "x"), "b c a");
    assert_eq!(layer(["horizontal"; 2], "-x"), "a c b");
    assert_eq!(layer(["horizontal"; 2], "y"), "a c b");
}

#[test]
fn boxplots_of_several_views_sort_by_their_visible_layers() {
    let layer = |parts: [&str; 2], sort: &str| {
        let view = |parts: &str| {
            format!(
                r#"{{"mark":{{"type":"boxplot","rule":false,"ticks":false,"outliers":false{parts}}},"encoding":{{
                  "x":{{"field":"c","type":"nominal","sort":{sort}}},"y":{{"field":"v","type":"quantitative"}}}}}}"#
            )
        };
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"b","v":10,"w":1}},{{"c":"a","v":1,"w":3}},{{"c":"c","v":5,"w":2}}]}},
              "layer":[{},{}]}}"#,
            view(parts[0]),
            view(parts[1])
        );
        shared_categories(&json, "x")
    };
    let (box_only, median_only) = (r#","median":false"#, r#","box":false"#);
    assert_eq!(layer([box_only; 2], r#""-y""#), "b c a");
    assert_eq!(layer([median_only; 2], r#""y""#), "a c b");
    // The boxes and the medians encode different fields of one table.
    assert_eq!(layer([box_only, median_only], r#""-y""#), "a b c");
    // Both read the summaries, which have no `w` to rank by: the data order stays.
    let mean = r#"{"field":"w","op":"mean"}"#;
    assert_eq!(layer([box_only, median_only], mean), "b a c");
    // With both parts in one view, no sort by the measure holds.
    assert_eq!(layer([""; 2], r#""-y""#), "a b c");
}

#[test]
fn views_match_whatever_order_their_channels_are_written_in() {
    let view = |channels: &str| {
        format!(
            r#"{{"mark":"point","encoding":{{"x":{{"field":"c","type":"nominal","sort":{{"field":"v","op":"sum"}}}},{channels}}}}}"#
        )
    };
    let y = r#""y":{"field":"k","type":"nominal","sort":["q","p"]}"#;
    let color = r#""color":{"field":"q","type":"nominal","sort":["n","m"]}"#;
    let json = format!(
        r#"{{"data":{{"values":[{{"c":"a","k":"p","v":2,"q":"m"}},{{"c":"b","k":"q","v":1,"q":"n"}}]}},
          "layer":[{},{}]}}"#,
        view(&format!("{y},{color}")),
        view(&format!("{color},{y}"))
    );
    assert_eq!(shared_categories(&json, "x"), "b a");
}

#[test]
fn lists_of_several_views_share_their_ranks() {
    // As Vega-Lite does: `b` and `c` both come first in their own list.
    let json = format!(
        r#"{{"layer":[{},{}]}}"#,
        sorted_view(
            "point",
            r#"{"values":[{"c":"b","v":1},{"c":"a","v":2}]}"#,
            "x",
            r#"["b","a"]"#
        ),
        sorted_view(
            "point",
            r#"{"values":[{"c":"c","v":1}]}"#,
            "x",
            r#"["c","a","b"]"#
        )
    );
    assert_eq!(shared_categories(&json, "x"), "b c a");
}

#[test]
fn a_data_field_named_like_a_time_unit_sorts_by_its_text() {
    let raw = r#"{"mark":"tick","data":{"values":[{"status (month)":"Jan","v":1},{"status (month)":"Feb","v":2}]},
      "encoding":{"x":{"field":"status (month)","type":"nominal"},"y":{"field":"v","type":"quantitative"}}}"#;
    let dated = r#"{"mark":"tick","data":{"values":[{"t":"2024-01-05T00:00:00","v":1},{"t":"2024-02-05T00:00:00","v":2}]},
      "encoding":{"x":{"field":"t","timeUnit":"month","type":"ordinal"},"y":{"field":"v","type":"quantitative"}}}"#;
    let json = format!(
        r#"{{"hconcat":[{{"layer":[{raw},{}]}},{dated}]}}"#,
        raw.replace("\"v\":1", "\"v\":3")
    );
    // The concatenated views keep an `x` scale each.
    let domains: Vec<String> = leaves(&json)
        .into_iter()
        .map(|leaf| match leaf.scales.x {
            Some(fulgur_chart::ir::VegaScaleDomain::Categories(labels)) => labels.join(" "),
            other => panic!("expected categories: {other:?}"),
        })
        .collect();
    assert_eq!(domains, ["Feb Jan", "Feb Jan", "Jan Feb"]);
}

#[test]
fn a_time_unit_view_lists_only_its_own_labels() {
    // Every view derives as many values as it has rows. Listing the labels of all views in
    // each of them would grow with the square of the views.
    let views: Vec<String> = (0..12)
        .map(|month| {
            let rows: Vec<String> = (1..=28)
                .map(|day| {
                    format!(
                        r#"{{"t":"2024-{:02}-{day:02}T00:00:00","v":{day}}}"#,
                        month + 1
                    )
                })
                .collect();
            format!(
                r#"{{"mark":"point","data":{{"values":[{}]}},"encoding":{{
                  "x":{{"field":"t","timeUnit":"yearmonthdate","type":"ordinal"}},
                  "y":{{"field":"v","type":"quantitative"}}}}}}"#,
                rows.join(",")
            )
        })
        .collect();
    let json = format!(r#"{{"layer":[{}]}}"#, views.join(","));
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 12 * 28,
        ..fulgur_chart::guard::InputLimits::default()
    };
    vegalite::parse_with_limits(&json, false, &limits).unwrap();
}

/// The x order of a layer of `views` (mark, x channel, other channels) over one table.
fn layered_x(views: [(&str, &str, &str); 2]) -> String {
    let views = views.map(|(mark, x, rest)| {
        format!(
            r#"{{"mark":{mark},"encoding":{{"x":{{{x}}},"y":{{"field":"v","type":"quantitative"}}{rest}}}}}"#
        )
    });
    let json = format!(
        r#"{{"data":{{"values":[
          {{"c":"b","k":"q","v":3,"w":1,"t":"2024-08-05T00:00:00"}},{{"c":"c","k":"p","v":5,"w":2,"t":"2024-01-05T00:00:00"}},
          {{"c":"b","k":"p","v":2,"w":9,"t":"2024-04-05T00:00:00"}},{{"c":"a","k":"q","v":4,"w":3,"t":"2024-02-05T00:00:00"}},
          {{"c":"b","k":"r","v":6,"w":1,"t":"2024-08-05T00:00:00"}},{{"c":"a","k":"r","v":1,"w":7,"t":"2024-01-05T00:00:00"}},
          {{"c":"b","k":"q","v":4.1,"w":1,"t":"2024-08-05T00:00:00"}},{{"c":"c","k":"p","v":6.2,"w":2,"t":"2024-01-05T00:00:00"}},
          {{"c":"b","k":"p","v":3.9,"w":9,"t":"2024-04-05T00:00:00"}},{{"c":"a","k":"q","v":5.3,"w":3,"t":"2024-02-05T00:00:00"}},
          {{"c":"b","k":"r","v":7.1,"w":1,"t":"2024-08-05T00:00:00"}},{{"c":"a","k":"r","v":2.7,"w":7,"t":"2024-01-05T00:00:00"}}]}},
          "layer":[{}]}}"#,
        views.join(",")
    );
    shared_categories(&json, "x")
}

const MEAN_W: &str = r#""field":"c","type":"nominal","sort":{"field":"w","op":"mean"}"#;
const COUNT_C: &str = r#""field":"c","type":"nominal","sort":{"op":"count","order":"descending"}"#;

#[test]
fn a_view_that_draws_its_records_as_they_are_shares_their_table() {
    let unsorted = r#""field":"c","type":"nominal","sort":null"#;
    // Lines keep invalid rows, so the `null` view reads the records like the sorted one.
    for (mark, expected) in [
        (r#""line""#, "c b a"),
        (r#""trail""#, "c b a"),
        // These marks drop invalid rows and stack them, which makes tables of their own.
        (r#""point""#, "a b c"),
        (r#""area""#, "a b c"),
        (r#"{"type":"line","point":true}"#, "a b c"),
        (r#"{"type":"line","point":false}"#, "c b a"),
    ] {
        let views = [(r#""bar""#, MEAN_W, ""), (mark, unsorted, "")];
        assert_eq!(layered_x(views), expected, "{mark}");
    }
    // Two discrete axes have no invalid values to drop.
    let json = format!(
        r#"{{"data":{BOTH},"encoding":{{"y":{{"field":"w","type":"ordinal"}}}},"layer":[
          {{"mark":"point","encoding":{{"x":{{{MEAN_W}}}}}}},
          {{"mark":"point","encoding":{{"x":{{{unsorted}}}}}}}]}}"#
    );
    assert_eq!(shared_categories(&json, "x"), "c b a");
}

#[test]
fn sorting_a_time_unit_by_its_dates_keeps_the_table() {
    let month =
        |sort: &str| format!(r#""field":"t","timeUnit":"month","type":"ordinal","sort":{sort}"#);
    let measure = month(r#""-y""#);
    let descending = month(r#""descending""#);
    assert_eq!(
        layered_x([(r#""bar""#, &measure, ""), (r#""line""#, &descending, "")]),
        "Aug Jan Feb Apr"
    );
    // The sort of another channel does not matter either, but its time unit does.
    let color = |sort: &str| format!(r#","color":{{{}}}"#, month(sort));
    let (descending, ascending) = (color(r#""descending""#), color(r#""ascending""#));
    let point = (r#""point""#, MEAN_W, descending.as_str());
    assert_eq!(
        layered_x([point, (r#""tick""#, MEAN_W, &ascending)]),
        "c b a"
    );
    assert_eq!(layered_x([point, (r#""tick""#, MEAN_W, "")]), "a b c");
}

#[test]
fn error_marks_and_boxplots_that_summarize_alike_share_a_table() {
    let mark = |name: &str, extent: &str| format!(r#"{{"type":"{name}","extent":{extent}}}"#);
    let layer = |marks: [String; 2], x: [&str; 2]| {
        layered_x([(&marks[0], x[0], ""), (&marks[1], x[1], "")])
    };
    let bar = |extent: &str| mark("errorbar", extent);
    let (stdev, stderr, ci) = (r#""stdev""#, r#""stderr""#, r#""ci""#);
    let band = mark("errorband", stdev);
    assert_eq!(layer([band, bar(stdev)], [MEAN_W; 2]), "b c a");
    assert_eq!(layer([bar(stdev), bar(stderr)], [MEAN_W; 2]), "b c a");
    assert_eq!(layer([bar(stdev), bar(ci)], [MEAN_W; 2]), "a b c");
    // The views may sort differently.
    let descending = r#""field":"c","type":"nominal","sort":"descending""#;
    assert_eq!(
        layer([bar(stdev), bar(stdev)], [COUNT_C, descending]),
        "b c a"
    );
    // The whiskers and boxes of a min-max boxplot read one table, others read several.
    let by_y = r#""field":"c","type":"nominal","sort":"y""#;
    for (extent, expected) in [(r#""min-max""#, "b c a"), ("1.5", "a b c")] {
        let marks = [mark("boxplot", extent), mark("boxplot", extent)];
        assert_eq!(layer(marks, [COUNT_C, by_y]), expected, "{extent}");
    }
}

#[test]
fn an_unsorted_aggregated_view_adds_its_groups_not_its_records() {
    let totals = r#"{"values":[{"c":"z","v":9,"w":0},{"c":"z","v":8,"w":0},{"c":"z","v":8,"w":0},
      {"c":"y","v":20,"w":50},{"c":"b","v":1,"w":4}]}"#;
    for (sort, expected) in [
        (r#"{"op":"count","order":"descending"}"#, "b a z y c"),
        (
            r#"{"field":"v","op":"max","order":"descending"}"#,
            "b c a z y",
        ),
        (r#"{"field":"w","op":"min"}"#, "z y b c a"),
    ] {
        let json = format!(
            r#"{{"layer":[{{"mark":"bar","data":{totals},"encoding":{{
              "x":{{"field":"c","type":"nominal","sort":null}},
              "y":{{"field":"v","aggregate":"sum","type":"quantitative"}}}}}},{}]}}"#,
            sorted_view("tick", BOTH, "x", sort)
        );
        assert_eq!(shared_categories(&json, "x"), expected, "{sort}");
    }
}

#[test]
fn different_time_units_share_one_order_of_dates() {
    let view = |unit: &str| {
        format!(
            r#"{{"mark":"tick","encoding":{{"x":{{"field":"t","timeUnit":"{unit}","type":"ordinal"}},
              "y":{{"field":"v","type":"quantitative"}}}}}}"#
        )
    };
    // A month without a year is a date of 2012 to Vega-Lite.
    for units in [["month", "yearmonth"], ["yearmonth", "month"]] {
        let json = format!(
            r#"{{"data":{{"values":[{{"t":"2024-02-05T00:00:00","v":1}},{{"t":"2024-01-05T00:00:00","v":2}}]}},
              "layer":[{},{}]}}"#,
            view(units[0]),
            view(units[1])
        );
        assert_eq!(
            shared_categories(&json, "x"),
            "Jan Feb Jan 2024 Feb 2024",
            "{units:?}"
        );
    }
}

#[test]
fn two_ends_on_one_field_limit_the_sorts_when_they_read_different_tables() {
    let rule = |sort: &str, y: &str| {
        format!(
            r#"{{"mark":"rule","encoding":{{"x":{{"field":"c","type":"nominal","sort":{sort}}},
              "x2":{{"field":"c"}},"y":{y}}}}}"#
        )
    };
    let order = |op: &str, y: &str| {
        let rule = rule(&format!(r#"{{"field":"w","op":"{op}"}}"#), y);
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"b","k":"q","v":3,"w":1}},{{"c":"c","k":"p","v":5,"w":2}},
              {{"c":"b","k":"p","v":2,"w":9}},{{"c":"a","k":"q","v":4,"w":3}},{{"c":"b","k":"r","v":6,"w":1}},
              {{"c":"a","k":"r","v":1,"w":7}}]}},"layer":[{rule},{rule}]}}"#
        );
        shared_categories(&json, "x")
    };
    // Dropping the invalid values of a measure gives the second end a table of its own.
    let measure = r#"{"field":"v","type":"quantitative"}"#;
    assert_eq!(order("mean", measure), "a b c");
    assert_eq!(order("min", measure), "b c a");
    assert_eq!(order("mean", r#"{"field":"k","type":"nominal"}"#), "c b a");

    // Without a sort both ends read the drawn rows, which then count once.
    let line = r#"{"mark":"line","encoding":{"x":{"field":"c","type":"nominal",
        "sort":{"op":"count","order":"descending"}},"y":{"field":"v","type":"quantitative"}}}"#;
    let json = format!(
        r#"{{"layer":[{{"data":{{"values":[{{"c":"a","v":1}},{{"c":"a","v":2}},{{"c":"d","v":3}},{{"c":"b","v":4}}]}},
            "layer":[{}]}},
          {{"data":{{"values":[{{"c":"d","v":1}},{{"c":"c","v":2}},{{"c":"b","v":3}},{{"c":"b","v":4}}]}},
            "layer":[{line}]}}]}}"#,
        rule("null", measure)
    );
    assert_eq!(shared_categories(&json, "x"), "b a d c");
}

#[test]
fn an_aggregated_view_adds_the_groups_and_measures_it_draws() {
    let order = |bars: &str, points: &str, sort: &str| {
        let json = format!(
            r#"{{"layer":[
              {{"mark":"bar","data":{{"values":{bars}}},"encoding":{{"x":{{"field":"c","type":"nominal","sort":null}},
                "y":{{"aggregate":"sum","field":"v","type":"quantitative"}},"color":{{"field":"g","type":"nominal"}}}}}},
              {{"mark":"point","data":{{"values":{points}}},"encoding":{{"x":{{"field":"c","type":"nominal","sort":{sort}}},
                "y":{{"field":"sum_v","type":"quantitative"}}}}}}]}}"#
        );
        shared_categories(&json, "x")
    };
    // The bars bring the sums they draw, which another view's sort can name.
    assert_eq!(
        order(
            r#"[{"c":"a","g":1,"v":1},{"c":"b","g":1,"v":10}]"#,
            r#"[{"c":"a","sum_v":20},{"c":"b","sum_v":5}]"#,
            r#"{"field":"sum_v","op":"min"}"#
        ),
        "a b"
    );
    // `1` and `1.0` are one group, so both categories count three rows.
    assert_eq!(
        order(
            r#"[{"c":"a","g":1,"v":1},{"c":"a","g":1.0,"v":1},{"c":"b","g":1,"v":1},{"c":"b","g":2,"v":1}]"#,
            r#"[{"c":"a","sum_v":1},{"c":"a","sum_v":2},{"c":"b","sum_v":3}]"#,
            r#"{"op":"count"}"#
        ),
        "a b"
    );
}

#[test]
fn an_aggregated_heatmap_adds_its_cells_not_its_records() {
    let json = r#"{"hconcat":[
      {"mark":"bar","data":{"values":[{"c":"c","k":"q","v":8},{"c":"a","k":"q","v":2}]},
       "encoding":{"x":{"field":"c","type":"nominal","sort":{"op":"count"}},"y":{"field":"v","type":"quantitative"}}},
      {"mark":"rect","data":{"values":[{"c":"a","k":"p","v":9},{"c":"c","k":"p","v":9},{"c":"c","k":"p","v":8}]},
       "encoding":{"x":{"field":"c","type":"nominal","sort":null},"y":{"field":"k","type":"nominal"},
         "color":{"aggregate":"mean","field":"v","type":"quantitative"}}}],
      "resolve":{"scale":{"x":"shared"}}}"#;
    assert_eq!(shared_categories(json, "x"), "c a");
}

#[test]
fn layers_of_one_table_keep_a_sort_by_any_aggregate() {
    let order = |aggregate: &str, sort: &str| {
        let bar = format!(
            r#"{{"mark":"bar","encoding":{{"x":{{"field":"c","type":"nominal","sort":"{sort}"}},
              "y":{{"aggregate":"{aggregate}","field":"v","type":"quantitative"}}}}}}"#
        );
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"a","v":10}},{{"c":"a","v":12}},{{"c":"b","v":1}},
              {{"c":"b","v":9}},{{"c":"d","v":4}},{{"c":"d","v":30}}]}},"layer":[{bar},{bar}]}}"#
        );
        shared_categories(&json, "x")
    };
    assert_eq!(order("q1", "y"), "b a d");
    assert_eq!(order("q1", "-y"), "a d b");
    assert_eq!(order("stdev", "-y"), "d b a");
}

#[test]
fn views_that_group_alike_share_one_table_with_all_their_measures() {
    let line = |aggregate: &str| {
        format!(
            r#"{{"mark":"line","encoding":{{"x":{{"field":"c","type":"nominal","sort":null}},
              "y":{{"aggregate":"{aggregate}","field":"v","type":"quantitative"}}}}}}"#
        )
    };
    let json = format!(
        r#"{{"layer":[
          {{"data":{{"values":[{{"c":"a","v":1}},{{"c":"a","v":1}},{{"c":"b","v":4}}]}},"layer":[{},{}]}},
          {{"data":{{"values":[{{"c":"a","max_v":10}},{{"c":"b","max_v":5}}]}},"mark":"point",
            "encoding":{{"x":{{"field":"c","type":"nominal","sort":{{"field":"max_v","op":"min"}}}},
              "y":{{"field":"max_v","type":"quantitative"}}}}}}]}}"#,
        line("sum"),
        line("max")
    );
    assert_eq!(shared_categories(&json, "x"), "a b");
}

#[test]
fn boxes_share_a_table_whatever_their_whiskers_reach() {
    let order = |extent: &str| {
        let boxes = |extent: &str| {
            format!(
                r#"{{"mark":{{"type":"boxplot","rule":false,"ticks":false,"outliers":false{extent}}},
                  "encoding":{{"x":{{"field":"c","type":"nominal","sort":{{"field":"lower_box_v","op":"mean"}}}},
                    "y":{{"field":"v","type":"quantitative"}}}}}}"#
            )
        };
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"b","v":1}},{{"c":"a","v":10}}]}},"layer":[{},{}]}}"#,
            boxes(""),
            boxes(extent)
        );
        shared_categories(&json, "x")
    };
    for extent in [
        "",
        r#","extent":1.5"#,
        r#","extent":2"#,
        r#","extent":"min-max""#,
    ] {
        assert_eq!(order(extent), "b a", "{extent}");
    }
}

#[test]
fn channels_that_swap_two_measures_drop_the_same_rows() {
    let point = |y: &str, size: &str| {
        format!(
            r#"{{"mark":"point","encoding":{{"x":{{"field":"c","type":"nominal","sort":null}},
              "y":{{"field":"{y}","type":"quantitative"}},"size":{{"field":"{size}","type":"quantitative"}}}}}}"#
        )
    };
    let json = format!(
        r#"{{"layer":[
          {{"data":{{"values":[{{"c":"a","v":1,"w":2}},{{"c":"a","v":2,"w":2}},{{"c":"a","v":3,"w":3}},{{"c":"b","v":4,"w":4}}]}},
            "layer":[{},{}]}},
          {{"data":{{"values":[{{"c":"a","v":1}},{{"c":"b","v":1}},{{"c":"b","v":2}},{{"c":"b","v":3}},{{"c":"b","v":4}}]}},
            "mark":"point","encoding":{{"x":{{"field":"c","type":"nominal","sort":{{"op":"count"}}}},
              "y":{{"field":"v","type":"quantitative"}}}}}}]}}"#,
        point("v", "w"),
        point("w", "v")
    );
    assert_eq!(shared_categories(&json, "x"), "a b");
}

#[test]
fn the_points_on_an_unstacked_area_read_a_table_of_their_own() {
    let layer = |point: bool| {
        let json = format!(
            r#"{{"data":{{"values":[{{"t":"2024-01-01","v":1,"g":"b","w":1}},{{"t":"2024-01-01","v":2,"g":"a","w":2}},
                {{"t":"2024-01-02","v":3,"g":"b","w":1}},{{"t":"2024-01-02","v":4,"g":"a","w":2}}]}},"layer":[
              {{"mark":"line","encoding":{{"x":{{"field":"t","type":"temporal"}},"y":{{"field":"v","type":"quantitative"}},
                "color":{{"field":"g","type":"nominal","sort":{{"field":"w","op":"mean"}}}}}}}},
              {{"mark":{{"type":"area","point":{point}}},"encoding":{{"x":{{"field":"t","type":"temporal"}},
                "y":{{"field":"v","type":"quantitative","stack":null}},"color":{{"field":"g","type":"nominal","sort":null}}}}}}]}}"#
        );
        shared_categories(&json, "color")
    };
    assert_eq!(layer(true), "a b");
    assert_eq!(layer(false), "b a");
}
