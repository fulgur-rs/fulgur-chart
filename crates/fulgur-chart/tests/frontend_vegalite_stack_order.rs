//! Stack order of Vega-Lite stacked bars and areas, and `encoding.order` on them.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const ROWS: &str = r#"[{"x":"A","y":1,"c":"a"},{"x":"A","y":2,"c":"b"},{"x":"A","y":3,"c":"c"},
    {"x":"B","y":2,"c":"a"},{"x":"B","y":2,"c":"b"},{"x":"B","y":1,"c":"c"}]"#;

fn spec(mark: &str, horizontal: bool, extra: &str) -> String {
    let (category, measure) = if horizontal { ("y", "x") } else { ("x", "y") };
    format!(
        r#"{{"data":{{"values":{ROWS}}},"mark":"{mark}","encoding":{{
            "{category}":{{"field":"x","type":"nominal"}},
            "{measure}":{{"field":"y","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal"}}{extra}}}}}"#
    )
}

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

/// Series names from the baseline outwards.
fn stack(spec: &ChartSpec) -> Vec<&str> {
    spec.series
        .iter()
        .map(|series| series.name.as_str())
        .collect()
}

/// Legend labels in drawing order.
fn legend(svg: &str) -> Vec<String> {
    ["a", "b", "c"]
        .into_iter()
        .filter_map(|name| {
            svg.find(&format!(">{name}<"))
                .map(|at| (at, name.to_string()))
        })
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_values()
        .collect()
}

#[test]
fn vertical_stacks_run_in_descending_color_order_with_the_legend_in_domain_order() {
    for mark in ["bar", "area"] {
        let parsed = parse_both(&spec(mark, false, ""));
        assert_eq!(stack(&parsed), ["c", "b", "a"], "{mark}");
        assert_eq!(legend(&render_chart(&parsed)), ["a", "b", "c"], "{mark}");
    }
}

#[test]
fn horizontal_stacks_run_in_ascending_color_order() {
    let parsed = parse_both(&spec("bar", true, ""));
    assert_eq!(stack(&parsed), ["a", "b", "c"]);
    assert_eq!(legend(&render_chart(&parsed)), ["a", "b", "c"]);
}

#[test]
fn an_order_on_the_color_field_sets_the_stack_direction() {
    for (horizontal, sort, expected) in [
        (false, "", ["a", "b", "c"]),
        (false, r#","sort":"ascending""#, ["a", "b", "c"]),
        (false, r#","sort":"descending""#, ["c", "b", "a"]),
        (true, r#","sort":"descending""#, ["c", "b", "a"]),
        (true, r#","sort":"ascending""#, ["a", "b", "c"]),
    ] {
        let extra = format!(r#","order":{{"field":"c","type":"nominal"{sort}}}"#);
        for mark in ["bar", "area"] {
            if mark == "area" && horizontal {
                continue;
            }
            let parsed = parse_both(&spec(mark, horizontal, &extra));
            assert_eq!(stack(&parsed), expected, "{mark} {extra}");
            assert_eq!(
                legend(&render_chart(&parsed)),
                ["a", "b", "c"],
                "{mark} {extra}"
            );
        }
    }
}

/// Fills of the bars in drawing order, skipping the background and the legend swatches.
fn bar_fills(svg: &str) -> Vec<&str> {
    svg.split("<rect ")
        .skip(1)
        .filter(|rect| !rect.starts_with("x=\"0\"") && !rect.contains("width=\"12\""))
        .filter_map(|rect| rect.split("fill=\"").nth(1))
        .filter_map(|fill| fill.split('"').next())
        .collect()
}

/// Fill of the bar drawn first (the bottom segment of the first stack).
fn first_bar_fill(svg: &str) -> &str {
    bar_fills(svg).first().copied().expect("a bar")
}

#[test]
fn layered_stacks_use_the_same_order() {
    let layered = |order: &str| {
        format!(
            r#"{{"data":{{"values":{ROWS}}},"layer":[{{"mark":"bar","encoding":{{
                "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal"}}{order}}}}}]}}"#
        )
    };
    for (order, bottom) in [
        ("", "#e45756"),
        (r#","order":{"field":"c","sort":"ascending"}"#, "#4c78a8"),
    ] {
        let json = layered(order);
        serde_json::from_str::<VegaLiteSpec>(&json).expect("typed schema");
        for strict in [false, true] {
            let svg = render_chart(&vegalite::parse(&json, strict).expect(&json));
            assert_eq!(first_bar_fill(&svg), bottom, "{json}");
            assert_eq!(legend(&svg), ["a", "b", "c"], "{json}");
        }
    }
}

#[test]
fn unsupported_orders_are_rejected() {
    let other_field = spec(
        "area",
        false,
        r#","order":{"field":"y","type":"quantitative"}"#,
    );
    for strict in [false, true] {
        let error = vegalite::parse(&other_field, strict).expect_err(&other_field);
        assert!(
            error.contains("encoding.order is only supported on the color field"),
            "{error}"
        );
    }
    let bad_sort = spec("bar", false, r#","order":{"field":"c","sort":"up"}"#);
    assert!(serde_json::from_str::<VegaLiteSpec>(&bad_sort).is_err());
    for strict in [false, true] {
        assert!(vegalite::parse(&bad_sort, strict).is_err());
    }
    let extra_key = spec("bar", false, r#","order":{"field":"c","aggregate":"sum"}"#);
    assert!(serde_json::from_str::<VegaLiteSpec>(&extra_key).is_err());
    assert!(vegalite::parse(&extra_key, true).is_err());
}

#[test]
fn the_stack_sorts_color_values_independently_of_the_color_sort() {
    // Vega-Lite sorts the stack by the color values; `color.sort` only orders the legend.
    for (color_sort, order, expected_stack) in [
        (r#""descending""#, "", ["c", "b", "a"]),
        (r#"["b","c","a"]"#, "", ["c", "b", "a"]),
        (
            r#""descending""#,
            r#","order":{"field":"c","sort":"ascending"}"#,
            ["a", "b", "c"],
        ),
        (
            r#"["b","c","a"]"#,
            r#","order":{"field":"c","sort":"ascending"}"#,
            ["a", "b", "c"],
        ),
    ] {
        let json = spec("bar", false, order).replace(
            r#""color":{"field":"c","type":"nominal"}"#,
            &format!(r#""color":{{"field":"c","type":"nominal","sort":{color_sort}}}"#),
        );
        let parsed = parse_both(&json);
        assert_eq!(stack(&parsed), expected_stack, "{json}");
        let expected_legend: Vec<String> = if color_sort.starts_with('[') {
            vec!["b".into(), "c".into(), "a".into()]
        } else {
            vec!["c".into(), "b".into(), "a".into()]
        };
        assert_eq!(legend(&render_chart(&parsed)), expected_legend, "{json}");
    }
}

#[test]
fn numeric_color_values_stack_numerically() {
    let json = spec("bar", false, "")
        .replace(r#""c":"a""#, r#""c":2"#)
        .replace(r#""c":"b""#, r#""c":10"#)
        .replace(r#""c":"c""#, r#""c":9"#)
        .replace(r#""type":"nominal"}}"#, r#""type":"ordinal"}}"#);
    let parsed = parse_both(&json);
    assert_eq!(stack(&parsed), ["10", "9", "2"], "{json}");
}

#[test]
fn numeric_looking_strings_stack_as_strings() {
    // Vega compares strings lexicographically even when they look like numbers.
    let json = spec("bar", true, "")
        .replace(r#""c":"a""#, r#""c":"2""#)
        .replace(r#""c":"b""#, r#""c":"10""#)
        .replace(r#""c":"c""#, r#""c":"9""#);
    let parsed = parse_both(&json);
    assert_eq!(stack(&parsed), ["10", "2", "9"], "{json}");
}

#[test]
fn time_unit_colors_stack_chronologically() {
    let json = spec("bar", true, "")
        .replace(r#""c":"a""#, r#""c":"2020-01-15""#)
        .replace(r#""c":"b""#, r#""c":"2020-02-15""#)
        .replace(r#""c":"c""#, r#""c":"2020-03-15""#)
        .replace(
            r#""color":{"field":"c","type":"nominal"}"#,
            r#""color":{"field":"c","type":"ordinal","timeUnit":"month"}"#,
        );
    let parsed = parse_both(&json);
    assert_eq!(stack(&parsed), ["Jan", "Feb", "Mar"], "{json}");
}

#[test]
fn unsorted_numeric_colors_stack_numerically() {
    // With `sort: null` the domain is first-seen; the stack is still sorted by value.
    let json = spec("bar", true, "")
        .replace(r#""c":"a""#, r#""c":0.000001"#)
        .replace(r#""c":"b""#, r#""c":10"#)
        .replace(r#""c":"c""#, r#""c":0.0000009"#)
        .replace(
            r#""color":{"field":"c","type":"nominal"}"#,
            r#""color":{"field":"c","type":"nominal","sort":null}"#,
        );
    let parsed = parse_both(&json);
    let stacked = stack(&parsed);
    assert_eq!(stacked.len(), 3);
    assert_eq!(stacked[2], "10", "{json}");
    assert!(stacked[0].contains('9'), "{stacked:?}");
}

fn month_spec(color_extra: &str) -> String {
    spec("bar", true, "")
        .replace(r#""c":"a""#, r#""c":"2020-01-15""#)
        .replace(r#""c":"b""#, r#""c":"2020-02-15""#)
        .replace(r#""c":"c""#, r#""c":"2020-03-15""#)
        .replace(
            r#""color":{"field":"c","type":"nominal"}"#,
            &format!(r#""color":{{"field":"c","type":"ordinal","timeUnit":"month"{color_extra}}}"#),
        )
}

#[test]
fn time_unit_colors_stack_by_date_whatever_their_sort() {
    // (color sort, fill of the Jan series given the domain order)
    for (extra, jan_fill) in [
        (r#","sort":"descending""#, "#2978b8"),
        (r#","sort":["Mar","Jan","Feb"]"#, "#5ba3cf"),
    ] {
        let json = month_spec(extra);
        assert_eq!(stack(&parse_both(&json)), ["Jan", "Feb", "Mar"], "{json}");
        // Inside a layer the horizontal stack also starts with Jan at the baseline.
        let (data, encoding) = json.split_once(r#","mark":"bar","encoding":"#).unwrap();
        let encoding = encoding.strip_suffix('}').unwrap();
        let layered = format!(r#"{data},"layer":[{{"mark":"bar","encoding":{encoding}}}]}}"#);
        for strict in [false, true] {
            let svg = render_chart(&vegalite::parse(&layered, strict).expect(&layered));
            assert_eq!(first_bar_fill(&svg), jan_fill, "{layered}");
        }
    }
}

#[test]
fn parentheses_in_a_field_name_do_not_make_it_a_time_unit() {
    let rows = r#"[{"x":"A","y":1,"c (unit)":"b"},{"x":"A","y":2,"c (unit)":"c"},
        {"x":"A","y":3,"c (unit)":"a"}]"#;
    let json = spec("bar", true, "").replace(ROWS, rows).replace(
        r#""color":{"field":"c","type":"nominal"}"#,
        r#""color":{"field":"c (unit)","type":"nominal","sort":null}"#,
    );
    assert_eq!(stack(&parse_both(&json)), ["a", "b", "c"], "{json}");
}

#[test]
fn temporal_colors_stack_by_timestamp_whatever_their_sort() {
    for (sort, order) in [
        (
            r#"["2020-03-15","2020-01-15","2020-02-15"]"#,
            r#","order":{"field":"c","sort":"ascending"}"#,
        ),
        (r#"["2020-03-15","2020-01-15","2020-02-15"]"#, ""),
        (r#""descending""#, ""),
    ] {
        let json = spec("bar", true, order)
            .replace(r#""c":"a""#, r#""c":"2020-01-15""#)
            .replace(r#""c":"b""#, r#""c":"2020-02-15""#)
            .replace(r#""c":"c""#, r#""c":"2020-03-15""#)
            .replace(
                r#""color":{"field":"c","type":"nominal"}"#,
                &format!(r#""color":{{"field":"c","type":"temporal","sort":{sort}}}"#),
            );
        assert_eq!(
            stack(&parse_both(&json)),
            ["1579046400000", "1581724800000", "1584230400000"],
            "{json}"
        );
    }
}

#[test]
fn an_order_may_name_a_time_unit_color_by_its_field() {
    let json = month_spec("").replace(
        r#""timeUnit":"month"}"#,
        r#""timeUnit":"month"},"order":{"field":"c","sort":"descending"}"#,
    );
    assert_eq!(stack(&parse_both(&json)), ["Mar", "Feb", "Jan"], "{json}");
}

#[test]
fn temporal_areas_stack_by_value_whatever_the_color_sort() {
    let rows = r#"[{"t":"2020-01-01","y":1,"c":"a"},{"t":"2020-01-01","y":2,"c":"b"},
        {"t":"2020-01-01","y":3,"c":"c"},{"t":"2020-01-02","y":1,"c":"a"},
        {"t":"2020-01-02","y":2,"c":"b"},{"t":"2020-01-02","y":3,"c":"c"}]"#;
    for sort in ["", r#","sort":"descending""#] {
        let json = format!(
            r#"{{"data":{{"values":{rows}}},"mark":"area","encoding":{{
                "x":{{"field":"t","type":"temporal"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal"{sort}}}}}}}"#
        );
        let parsed = vegalite::parse(&json, false).unwrap_or_else(|e| panic!("{json}: {e}"));
        assert_eq!(stack(&parsed), ["c", "b", "a"], "{json}");
    }
}

#[test]
fn mixed_number_and_string_colors_sort_without_panicking() {
    let mut rows = Vec::new();
    for index in 0..100 {
        let color = if index % 2 == 0 {
            format!("{}", index * 7 % 31)
        } else {
            format!("\"{}\"", index * 11 % 37)
        };
        rows.push(format!(r#"{{"x":"A","y":1,"c":{color}}}"#));
    }
    let json = spec("bar", true, "")
        .replace(ROWS, &format!("[{}]", rows.join(",")))
        .replace(
            r#""color":{"field":"c","type":"nominal"}"#,
            r#""color":{"field":"c","type":"nominal","sort":null}"#,
        );
    let parsed = parse_both(&json);
    // Numbers come first, in numeric order.
    assert_eq!(stack(&parsed)[0], "0", "{:?}", stack(&parsed));
}

#[test]
fn time_unit_keys_stay_in_their_own_view() {
    let json = r#"{"hconcat":[
      {"data":{"values":[{"x":"A","y":1,"c":"2020-08-01"},{"x":"A","y":1,"c":"2020-01-01"}]},
       "mark":"bar","encoding":{"y":{"field":"x","type":"nominal"},
         "x":{"field":"y","type":"quantitative"},
         "color":{"field":"c","type":"ordinal","timeUnit":"month"}}},
      {"data":{"values":[{"x":"A","y":1,"c (month)":"Mar"},{"x":"A","y":1,"c (month)":"Jan"},
         {"x":"A","y":1,"c (month)":"Feb"}]},
       "mark":"bar","encoding":{"y":{"field":"x","type":"nominal"},
         "x":{"field":"y","type":"quantitative"},
         "color":{"field":"c (month)","type":"nominal","sort":null}}}]}"#;
    for strict in [false, true] {
        let parsed = vegalite::parse(json, strict).expect(json);
        let fulgur_chart::ir::ChartKind::VegaComposition(root) = &parsed.kind else {
            panic!("not a composition: {:?}", parsed.kind);
        };
        let fulgur_chart::ir::VegaCompositionNode::Concat(concat) = root.as_ref() else {
            panic!("not an hconcat");
        };
        let leaf_stack = |index: usize| match &concat.children[index] {
            fulgur_chart::ir::VegaCompositionNode::Unit(leaf) => leaf
                .spec
                .series
                .iter()
                .map(|series| series.name.clone())
                .collect::<Vec<_>>(),
            _ => panic!("not a unit"),
        };
        assert_eq!(leaf_stack(0), ["Jan", "Aug"]);
        // The second view has an ordinary column: its stack is lexical.
        assert_eq!(leaf_stack(1), ["Feb", "Jan", "Mar"]);
    }
}

#[test]
fn a_layered_order_may_name_a_time_unit_color_by_its_field() {
    let json = month_spec("").replace(
        r#""timeUnit":"month"}"#,
        r#""timeUnit":"month"},"order":{"field":"c","sort":"descending"}"#,
    );
    let (data, encoding) = json.split_once(r#","mark":"bar","encoding":"#).unwrap();
    let encoding = encoding.strip_suffix('}').unwrap();
    let layered = format!(r#"{data},"layer":[{{"mark":"bar","encoding":{encoding}}}]}}"#);
    for strict in [false, true] {
        let parsed = vegalite::parse(&layered, strict).unwrap_or_else(|e| panic!("{layered}: {e}"));
        // Mar (the third domain entry) starts the horizontal stack.
        assert_eq!(
            first_bar_fill(&render_chart(&parsed)),
            "#2978b8",
            "{layered}"
        );
    }
}

#[test]
fn an_order_may_name_a_temporal_time_unit_color_by_its_field() {
    let json = month_spec("")
        .replace(
            r#""type":"ordinal","timeUnit":"month""#,
            r#""timeUnit":"month""#,
        )
        .replace(
            r#""timeUnit":"month"}"#,
            r#""timeUnit":"month"},"order":{"field":"c","sort":"descending"}"#,
        );
    for strict in [false, true] {
        let parsed = vegalite::parse(&json, strict).unwrap_or_else(|e| panic!("{json}: {e}"));
        let svg = render_chart(&parsed);
        let left = |fill: &str| {
            let bar = svg.split("<rect x=\"").find(|bar| bar.contains(fill));
            let bar = bar.unwrap_or_else(|| panic!("no bar {fill}: {svg}"));
            bar.split('"').next().unwrap().parse::<f64>().unwrap()
        };
        // March, the darkest, is at the start of the stack and January at its end.
        assert!(left("#4690c5") < left("#60a1ce"), "{svg}");
        assert!(left("#60a1ce") < left("#79b3d7"), "{svg}");
    }
}

#[test]
fn integral_float_colors_keep_their_shared_palette_entries_across_views() {
    let view = |value: &str| {
        format!(
            r#"{{"data":{{"values":[{{"x":"A","y":1,"c":{value}}}]}},"mark":"bar","encoding":{{
                "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal"}}}}}}"#
        )
    };
    let json = format!(r#"{{"hconcat":[{},{}]}}"#, view("1.0"), view("2.0"));
    let svg =
        render_chart(&vegalite::parse(&json, false).unwrap_or_else(|e| panic!("{json}: {e}")));
    for fill in ["#4c78a8", "#f58518"] {
        assert!(
            svg.contains(&format!(r#"fill="{fill}""#)),
            "{fill} missing: {svg}"
        );
    }
}

#[test]
fn numbers_compare_numerically_even_when_a_string_shares_their_label() {
    let rows = r#"[{"t":"2020-01-01","y":1,"c":2},{"t":"2020-01-01","y":2,"c":10},
        {"t":"2020-01-01","y":3,"c":"2"},{"t":"2020-01-02","y":1,"c":2},
        {"t":"2020-01-02","y":2,"c":10},{"t":"2020-01-02","y":3,"c":"2"}]"#;
    let json = format!(
        r#"{{"data":{{"values":{rows}}},"mark":"area","encoding":{{
            "x":{{"field":"t","type":"temporal"}},"y":{{"field":"y","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal"}}}}}}"#
    );
    let parsed = vegalite::parse(&json, false).unwrap_or_else(|e| panic!("{json}: {e}"));
    let names = stack(&parsed);
    // Descending on y: 10 sits at the baseline, above every series labelled 2.
    assert_eq!(names.first(), Some(&"10"), "{json}: {names:?}");
}

#[cfg(feature = "geo")]
#[test]
fn integral_float_geoshape_colors_keep_their_shared_palette_entries() {
    let view = |value: &str| {
        format!(
            r#"{{"data":{{"values":[{{"type":"Feature","properties":{{"c":{value}}},
                "geometry":{{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]}}}}]}},
                "mark":"geoshape","encoding":{{"color":{{"field":"c","type":"nominal"}}}}}}"#
        )
    };
    let json = format!(r#"{{"hconcat":[{},{}]}}"#, view("1.0"), view("2.0"));
    let svg =
        render_chart(&vegalite::parse(&json, false).unwrap_or_else(|e| panic!("{json}: {e}")));
    for fill in ["#4c78a8", "#f58518"] {
        assert!(
            svg.contains(&format!(r#"fill="{fill}""#)),
            "{fill} missing: {svg}"
        );
    }
}

#[test]
fn views_deriving_the_same_time_unit_over_shared_data_each_stack_by_date() {
    let json = month_spec("");
    let (data, encoding) = json.split_once(r#","mark":"bar","encoding":"#).unwrap();
    let encoding = encoding.strip_suffix('}').unwrap();
    let layered = format!(
        r#"{data},"hconcat":[{{"mark":"bar","encoding":{encoding}}},{{"mark":"bar","encoding":{encoding}}}]}}"#
    );
    let parsed = vegalite::parse(&layered, false).unwrap_or_else(|e| panic!("{layered}: {e}"));
    // Jan (the first domain entry) starts the horizontal stacks of both views: each
    // view draws its six segments (two stacks of three) in turn.
    let svg = render_chart(&parsed);
    let fills = bar_fills(&svg);
    assert_eq!(fills.len(), 12, "{fills:?}");
    for layer in fills.chunks(6) {
        assert_eq!(layer[0], "#9cc8e2", "{fills:?}");
        assert_eq!(layer[3], "#9cc8e2", "{fills:?}");
    }
}

#[test]
fn temporal_colors_mixing_epoch_numbers_and_dates_stack_by_time() {
    let rows = r#"[{"x":"A","y":1,"c":1893456000000},{"x":"A","y":2,"c":"2020-01-01"}]"#;
    let json = format!(
        r#"{{"data":{{"values":{rows}}},"mark":"bar","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
            "color":{{"field":"c","type":"temporal"}}}}}}"#
    );
    let parsed = vegalite::parse(&json, false).unwrap_or_else(|e| panic!("{json}: {e}"));
    let names = stack(&parsed);
    // Descending on y: the later 2030 timestamp sits at the baseline.
    assert_eq!(names.len(), 2, "{json}");
    assert!(!names[0].starts_with("2020"), "{json}: {names:?}");
}

#[test]
fn large_integral_colors_share_a_series_whatever_their_json_form() {
    let rows = r#"[{"x":"A","y":1,"c":9007199254740992},{"x":"B","y":2,"c":9007199254740992.0}]"#;
    let json = format!(
        r#"{{"data":{{"values":{rows}}},"mark":"bar","encoding":{{
            "x":{{"field":"x","type":"nominal"}},"y":{{"field":"y","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal"}}}}}}"#
    );
    let parsed = vegalite::parse(&json, false).unwrap_or_else(|e| panic!("{json}: {e}"));
    assert_eq!(stack(&parsed), ["9007199254740992"], "{json}");
}
