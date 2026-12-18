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

fn series_names(spec: &ChartSpec) -> Vec<&str> {
    spec.series
        .iter()
        .map(|series| series.name.as_str())
        .collect()
}

#[test]
fn discrete_axes_and_colors_sort_ascending_by_default() {
    let spec = bar("", "");
    assert_eq!(spec.categories, ["a", "b", "c"]);
    assert_eq!(series_names(&spec), ["x", "y"]);
    // Values follow their categories: x=[a:0, b:4, c:3], y=[a:2, b:1, c:0].
    assert_eq!(spec.series[0].values, [0.0, 4.0, 3.0]);
    assert_eq!(spec.series[1].values, [2.0, 1.0, 0.0]);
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
