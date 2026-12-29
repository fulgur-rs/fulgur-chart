//! Missing values (`null` or no field) in Vega-Lite data. Expectations were checked against
//! Vega-Lite 6.5.0 with Vega 6.4.0.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;
use serde_json::{Value, json};

fn parse(spec: &Value) -> ChartSpec {
    vegalite::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}: {spec}"))
}

fn error(spec: &Value) -> String {
    vegalite::parse(&spec.to_string(), true).unwrap_err()
}

fn render(spec: &Value) -> String {
    fulgur_chart::render::render_chart(&parse(spec))
}

fn unit(mark: &str, rows: Value, encoding: Value) -> Value {
    json!({"data": {"values": rows}, "mark": mark, "encoding": encoding})
}

fn xy(x_type: &str) -> Value {
    json!({"x": {"field": "x", "type": x_type}, "y": {"field": "y", "type": "quantitative"}})
}

fn with(mut encoding: Value, channel: &str, definition: Value) -> Value {
    encoding[channel] = definition;
    encoding
}

/// Series values with gaps as `None`.
fn values(spec: &ChartSpec) -> Vec<Vec<Option<f64>>> {
    let gap = |value: &f64| (!value.is_nan()).then_some(*value);
    spec.series
        .iter()
        .map(|series| series.values.iter().map(gap).collect())
        .collect()
}

fn absent(spec: &ChartSpec, series: usize) -> Vec<bool> {
    let style = spec.series[series].line_style.as_ref();
    style.map_or(Vec::new(), |style| style.absent_categories.clone())
}

fn hole() -> Value {
    json!([{"x": "a", "y": 1}, {"x": "b", "y": null}, {"x": "c"}, {"x": "d", "y": 4}])
}

fn uneven() -> Value {
    json!([
        {"x": "a", "y": 1, "s": "p"}, {"x": "b", "y": 2, "s": "p"}, {"x": "c", "y": 3, "s": "p"},
        {"x": "a", "y": 4, "s": "q"}, {"x": "c", "y": 6, "s": "q"}
    ])
}

const COLOR: fn() -> Value = || json!({"field": "s", "type": "nominal"});

#[test]
fn bars_leave_out_records_without_a_value() {
    let spec = parse(&unit("bar", hole(), xy("nominal")));
    assert_eq!(spec.categories, ["a", "d"]);
    assert_eq!(values(&spec), [[Some(1.0), Some(4.0)]]);
}

#[test]
fn points_leave_out_records_without_a_position_or_size() {
    let rows = json!([
        {"x": 1, "y": 1, "z": 1}, {"x": null, "y": 2, "z": 1}, {"x": 3, "z": 1},
        {"x": 4, "y": 4, "z": null}, {"x": 5, "y": 5, "z": 9}
    ]);
    let size = json!({"field": "z", "type": "quantitative"});
    let encoding = with(xy("quantitative"), "size", size);
    let spec = parse(&unit("point", rows, encoding));
    let xs: Vec<f64> = spec.series[0].points.iter().map(|point| point.x).collect();
    assert_eq!(xs, [1.0, 5.0]);
}

#[test]
fn paths_break_at_a_missing_value_and_keep_its_category() {
    for mark in ["line", "area", "trail"] {
        let spec = parse(&unit(mark, hole(), xy("nominal")));
        assert_eq!(spec.categories, ["a", "b", "c", "d"], "{mark}");
        assert_eq!(
            values(&spec),
            [[Some(1.0), None, None, Some(4.0)]],
            "{mark}"
        );
        assert!(!absent(&spec, 0).contains(&true), "{mark}");
        render(&unit(mark, hole(), xy("nominal")));
    }
}

#[test]
fn temporal_lines_break_at_a_missing_value() {
    let rows = json!([
        {"x": "2024-01-01", "y": 1}, {"x": "2024-01-02", "y": null},
        {"x": "2024-01-03", "y": 3}, {"x": null, "y": 9}
    ]);
    let spec = parse(&unit("line", rows, xy("temporal")));
    assert_eq!(values(&spec), [[Some(1.0), None, Some(3.0)]]);
}

#[test]
fn lines_pass_over_categories_their_series_lacks() {
    for mark in ["line", "trail"] {
        let spec = parse(&unit(mark, uneven(), with(xy("nominal"), "color", COLOR())));
        assert_eq!(values(&spec)[1], [Some(4.0), None, Some(6.0)], "{mark}");
        assert_eq!(absent(&spec, 1), [false, true, false], "{mark}");
    }
}

#[test]
fn stacked_areas_count_absent_records_as_zero() {
    let encoding = with(xy("nominal"), "color", COLOR());
    let spec = parse(&unit("area", uneven(), encoding.clone()));
    assert!(values(&spec).contains(&vec![Some(4.0), Some(0.0), Some(6.0)]));

    // The imputed vertex gets no point.
    let mut points = unit("area", uneven(), encoding.clone());
    points["mark"] = json!({"type": "area", "point": true});
    let markers = render(&points).matches("<circle").count();
    let legend = 2;
    assert_eq!(markers, 5 + legend);

    let mut overlay = encoding;
    overlay["y"]["stack"] = Value::Null;
    let spec = parse(&unit("area", uneven(), overlay));
    assert!(values(&spec).contains(&vec![Some(4.0), None, Some(6.0)]));
}

#[test]
fn missing_categories_get_a_label_that_sorts_first() {
    let rows = json!([{"x": "b", "y": 1}, {"y": 2}, {"x": null, "y": 3}, {"x": "a", "y": 4}]);
    for mark in ["bar", "line"] {
        let spec = parse(&unit(mark, rows.clone(), xy("nominal")));
        assert_eq!(spec.categories.len(), 4, "{mark}");
        assert_eq!(spec.categories[2..], ["a", "b"], "{mark}");
        // The two are equal to Vega, which keeps their order in the data.
        assert_eq!(spec.categories[..2], ["undefined", "null"], "{mark}");
    }
}

#[test]
fn aggregates_without_a_valid_value_are_missing() {
    let rows = json!([
        {"x": "a", "y": 1}, {"x": "a", "y": null}, {"x": "b", "y": null}, {"x": "c", "y": 5}
    ]);
    for op in ["mean", "sum", "min", "median"] {
        let mut encoding = xy("nominal");
        encoding["y"]["aggregate"] = json!(op);
        let bar = parse(&unit("bar", rows.clone(), encoding.clone()));
        assert_eq!(bar.categories, ["a", "c"], "{op}");
        let line = parse(&unit("line", rows.clone(), encoding));
        assert_eq!(values(&line), [[Some(1.0), None, Some(5.0)]], "{op}");
    }
    let count = json!({"x": {"field": "x", "type": "nominal"},
        "y": {"aggregate": "count", "type": "quantitative"}});
    let spec = parse(&unit("bar", rows, count));
    assert_eq!(values(&spec), [[Some(2.0), Some(1.0), Some(1.0)]]);
}

#[test]
fn heatmap_means_ignore_missing_values() {
    let rows = |hole: Value| {
        json!([
            {"x": "a", "y": "p", "c": 1}, {"x": "a", "y": "p", "c": hole},
            {"x": "b", "y": "p", "c": 5}
        ])
    };
    let encoding = json!({
        "x": {"field": "x", "type": "nominal"}, "y": {"field": "y", "type": "nominal"},
        "color": {"field": "c", "type": "quantitative", "aggregate": "mean"}
    });
    let with_null = render(&unit("rect", rows(Value::Null), encoding.clone()));
    assert_eq!(with_null, render(&unit("rect", rows(json!(1)), encoding)));
}

#[test]
fn trails_break_at_a_missing_size() {
    let rows = json!([
        {"x": "a", "y": 1, "z": 1}, {"x": "b", "y": 2, "z": 2}, {"x": "c", "y": 3, "z": null},
        {"x": "d", "y": 4, "z": 4}, {"x": "e", "y": 5, "z": 5}
    ]);
    let size = json!({"field": "z", "type": "quantitative"});
    let encoding = with(xy("nominal"), "size", size);
    let spec = unit("trail", rows, encoding);
    let widths = parse(&spec).series[0].trail_widths_slice().to_vec();
    let missing: Vec<bool> = widths.iter().map(|width| width.is_nan()).collect();
    assert_eq!(missing, [false, false, true, false, false]);
    render(&spec);
}

#[test]
fn composed_views_handle_missing_values() {
    let line = json!({"mark": "line", "encoding": xy("nominal")});
    let bar = json!({"mark": "bar", "encoding": xy("nominal")});
    for composition in ["layer", "hconcat"] {
        let svg = render(&json!({"data": {"values": hole()}, composition: [line, bar]}));
        assert!(!svg.contains("NaN"), "{composition}");
    }
}

#[test]
fn filter_mode_drops_the_record_from_paths() {
    let mut spec = unit("line", hole(), xy("nominal"));
    spec["mark"] = json!({"type": "line", "invalid": "filter"});
    let own = parse(&spec);
    assert_eq!(own.categories, ["a", "d"]);
    spec["mark"] = json!("line");
    spec["config"] = json!({"mark": {"invalid": "filter"}});
    let parsed = vegalite::parse(&spec.to_string(), false).unwrap();
    assert_eq!(values(&parsed), values(&own));
}

#[test]
fn unsupported_modes_fail_only_when_data_is_missing() {
    for mode in ["show", "break-paths-filter-domains"] {
        let mut spec = unit("line", hole(), xy("nominal"));
        spec["mark"] = json!({"type": "line", "invalid": mode});
        assert!(error(&spec).contains("invalid mode"), "{mode}");
        spec["data"]["values"] = json!([{"x": "a", "y": 1}, {"x": "b", "y": 2}]);
        parse(&spec);
    }
}

#[test]
fn a_field_no_record_has_is_still_an_error() {
    let mut encoding = xy("nominal");
    encoding["y"]["field"] = json!("typo");
    for mark in ["bar", "line", "point"] {
        let message = error(&unit(mark, hole(), encoding.clone()));
        assert!(message.contains("typo"), "{mark}: {message}");
    }
}

#[test]
fn misspelled_fields_of_aggregates_and_time_units_are_errors() {
    let mut encoding = xy("nominal");
    encoding["y"]["field"] = json!("typo");
    for op in ["mean", "min", "sum"] {
        encoding["y"]["aggregate"] = json!(op);
        for mark in ["bar", "line"] {
            let message = error(&unit(mark, hole(), encoding.clone()));
            assert!(message.contains("typo"), "{mark} {op}: {message}");
        }
    }
    for kind in ["ordinal", "temporal"] {
        let mut encoding = xy(kind);
        encoding["x"]["field"] = json!("typo");
        encoding["x"]["timeUnit"] = json!("month");
        let message = error(&unit("line", hole(), encoding));
        assert!(message.contains("typo"), "{kind}: {message}");
    }
}

#[test]
fn dropped_records_count_toward_the_row_limit() {
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 3,
        ..Default::default()
    };
    for mark in ["bar", "point", "boxplot", "tick", "rule", "text"] {
        let spec = unit(mark, hole(), xy("nominal")).to_string();
        let message = vegalite::parse_with_limits(&spec, true, &limits).unwrap_err();
        assert!(
            message.contains("max_total_data_points"),
            "{mark}: {message}"
        );
    }
}

#[test]
fn view_size_counts_the_drawn_categories() {
    assert_eq!(parse(&unit("bar", hole(), xy("nominal"))).width, 40.0);
    assert_eq!(parse(&unit("line", hole(), xy("nominal"))).width, 80.0);
    let mut mean = xy("nominal");
    mean["y"]["aggregate"] = json!("mean");
    assert_eq!(parse(&unit("bar", hole(), mean)).width, 40.0);
}

#[test]
fn trails_without_any_size_draw_nothing() {
    let rows = json!([{"x": "a", "y": 1, "z": null}, {"x": "b", "y": 2, "z": null}]);
    let size = json!({"field": "z", "type": "quantitative"});
    let spec = parse(&unit("trail", rows, with(xy("nominal"), "size", size)));
    let widths = spec.series[0].trail_widths_slice();
    assert!(widths.iter().all(|width| width.is_nan()));
}

/// How many circles the chart has, legend symbols included.
fn markers(svg: &str) -> usize {
    svg.matches("<circle").count()
}

#[test]
fn layered_series_pass_over_categories_only_other_views_have() {
    let bars =
        json!([{"x": "a", "y": 1}, {"x": "b", "y": 2}, {"x": "c", "y": 3}, {"x": "d", "y": 4}]);
    let layered = |rows: Value| {
        let encoding = with(xy("nominal"), "color", COLOR());
        render(&json!({"layer": [
            {"data": {"values": bars}, "mark": "bar", "encoding": xy("nominal")},
            {"data": {"values": rows}, "mark": {"type": "line", "point": true},
             "encoding": encoding}
        ]}))
    };
    let full = layered(json!([{"x": "b", "y": 5, "s": "p"}, {"x": "d", "y": 5, "s": "p"}]));
    // One line over the category that only the bars have, with both of its markers.
    assert!(
        full.contains("<polyline") || full.contains("<path"),
        "{full}"
    );
    let sparse = layered(json!([
        {"x": "b", "y": 5, "s": "p"}, {"x": "c", "y": 5, "s": "p"}, {"x": "d", "y": 5, "s": "p"},
        {"x": "b", "y": 4, "s": "q"}, {"x": "d", "y": 6, "s": "q"}
    ]));
    let without = layered(json!([
        {"x": "b", "y": 5, "s": "p"}, {"x": "c", "y": 5, "s": "p"}, {"x": "d", "y": 6, "s": "q"}
    ]));
    assert_eq!(markers(&sparse), markers(&without) + 2);
}

#[test]
fn layers_of_one_table_keep_a_missing_value_in_its_place() {
    let layers = json!([{"mark": "bar"}, {"mark": "line"}]);
    let spec = json!({"data": {"values": hole()}, "encoding": xy("nominal"), "layer": layers});
    let svg = render(&spec);
    let at = |label: &str| svg.find(&format!(">{label}</text>")).expect("axis label");
    assert!(at("a") < at("b") && at("b") < at("c") && at("c") < at("d"));
    // The line breaks at b and c, which leaves nothing to join.
    assert!(!svg.contains("<polyline"), "{svg}");
}

#[test]
fn layers_of_one_table_keep_their_sort_when_values_are_missing() {
    let rows = |hole: Value, color: Value| {
        json!([
            {"x": "e", "y": 20, "s": "p"}, {"x": "c", "y": 5, "s": color},
            {"x": "f", "y": 11, "s": "q"}, {"x": "c", "y": hole, "s": "p"},
            {"x": "d", "y": 4, "s": "p"}, {"x": "d", "y": 18, "s": "q"},
            {"x": "f", "y": 3, "s": "p"}, {"x": "e", "y": 10, "s": "q"}
        ])
    };
    let order = |rows: Value, sort: Value, layers: Value| {
        let mut encoding = xy("nominal");
        encoding["x"]["sort"] = sort;
        let svg = render(&json!({
            "data": {"values": rows}, "encoding": encoding, "layer": layers
        }));
        let mut labels: Vec<_> = ["c", "d", "e", "f"]
            .into_iter()
            .map(|label| (svg.find(&format!(">{label}</text>")).unwrap(), label))
            .collect();
        labels.sort_unstable();
        labels
            .into_iter()
            .map(|(_, label)| label)
            .collect::<String>()
    };
    let colored = json!([{"mark": "line", "encoding": {"color": COLOR()}},
        {"mark": "bar", "encoding": {"color": COLOR()}}]);
    let null_y = || rows(Value::Null, json!("q"));
    assert_eq!(order(null_y(), json!("-y"), colored.clone()), "edfc");
    assert_eq!(order(null_y(), json!("y"), colored), "cfde");
    // The count includes the record without a value.
    let points = json!([{"mark": "line", "encoding": {"color": COLOR()}}, {"mark": "point"}]);
    let count = json!({"op": "count", "order": "descending"});
    assert_eq!(order(null_y(), count, points), "ecfd");
    let labeled = json!([{"mark": "bar", "encoding": {"color": COLOR()}}, {"mark": "point"}]);
    let null_color = rows(json!(0), Value::Null);
    assert_eq!(order(null_color, json!("-y"), labeled), "edfc");
}

#[test]
fn an_overridden_color_does_not_drop_records() {
    let rows = json!([{"x": "a", "y": 1, "c": 1}, {"x": "b", "y": 2, "c": null}]);
    let color = json!({"field": "c", "type": "quantitative"});
    let encoding = with(xy("nominal"), "color", color);
    let encoding = with(encoding, "fill", json!({"value": "red"}));
    let spec = parse(&unit("bar", rows, encoding));
    assert_eq!(values(&spec), [[Some(1.0), Some(2.0)]]);
}

#[test]
fn trails_keep_a_missing_size_when_all_others_are_equal() {
    let rows = json!([
        {"x": "a", "y": 1, "z": 0}, {"x": "b", "y": 2, "z": null}, {"x": "c", "y": 3, "z": 0}
    ]);
    let size = json!({"field": "z", "type": "quantitative"});
    let spec = parse(&unit("trail", rows, with(xy("nominal"), "size", size)));
    let widths = spec.series[0].trail_widths_slice();
    assert!(!widths[0].is_nan() && widths[1].is_nan() && !widths[2].is_nan());
}

#[test]
fn aggregated_layers_sort_a_missing_category_first() {
    let layer = |mark: &str, op: &str| {
        json!({"mark": mark, "encoding": {
            "x": {"field": "x", "type": "nominal"},
            "y": {"field": "y", "type": "quantitative", "aggregate": op}
        }})
    };
    let rows = json!([{"x": "a", "y": 1}, {"y": 2}, {"x": null, "y": 3}, {"x": "b", "y": 4}]);
    let layers = [layer("bar", "sum"), layer("line", "mean")];
    let svg = render(&json!({"data": {"values": rows}, "width": 300, "layer": layers}));
    let at = |label: &str| svg.find(&format!(">{label}</text>")).expect("axis label");
    assert!(at("undefined") < at("null") && at("null") < at("a") && at("a") < at("b"));
}

#[test]
fn a_category_sorted_by_itself_ranks_missing_values_lowest() {
    let rows = json!([{"x": "c", "y": 8}, {"x": null, "y": 4}, {"x": "a", "y": 5}]);
    let largest = json!({"field": "x", "op": "max", "order": "descending"});
    for (sort, expected) in [
        (json!("x"), ["null", "a", "c"]),
        (json!({"field": "x"}), ["null", "a", "c"]),
        (json!("-x"), ["c", "a", "null"]),
        (largest, ["c", "a", "null"]),
    ] {
        let mut encoding = xy("nominal");
        encoding["x"]["sort"] = sort.clone();
        let single = parse(&unit("bar", rows.clone(), encoding.clone()));
        assert_eq!(single.categories, expected, "{sort}");
        let svg = render(
            &json!({"width": 300, "data": {"values": rows}, "encoding": encoding,
            "layer": [{"mark": "bar"}, {"mark": "point"}]}),
        );
        let at = |label: &str| svg.find(&format!(">{label}</text>")).expect("axis label");
        let places = expected.map(at);
        assert!(places.is_sorted(), "{sort}");
    }
}

#[test]
fn the_mode_of_the_mark_wins_over_config() {
    let mut spec = unit("line", hole(), xy("nominal"));
    spec["mark"] = json!({"type": "line", "invalid": "break-paths-show-path-domains"});
    for key in ["mark", "line"] {
        spec["config"] = json!({key: {"invalid": "filter"}});
        let parsed = vegalite::parse(&spec.to_string(), false).unwrap();
        assert_eq!(parsed.categories, ["a", "b", "c", "d"], "{key}");
        assert_eq!(
            values(&parsed),
            [[Some(1.0), None, None, Some(4.0)]],
            "{key}"
        );
    }
}

#[test]
fn missing_colors_of_temporal_lines_keep_the_data_order() {
    let rows = json!([
        {"x": "2024-01-01", "y": 1}, {"x": "2024-01-01", "y": 2, "s": null},
        {"x": "2024-01-02", "y": 3, "s": "a"}
    ]);
    let encoding = with(xy("temporal"), "color", COLOR());
    let spec = parse(&unit("line", rows, encoding));
    let names: Vec<_> = spec.series.iter().map(|series| &*series.name).collect();
    assert_eq!(names, ["undefined", "null", "a"]);
}

#[test]
fn missing_dates_stack_before_the_others_in_ascending_order() {
    let rows = json!([
        {"x": "a", "y": 1, "s": null}, {"x": "a", "y": 2, "s": "12/1/2023"},
        {"x": "a", "y": 3, "s": "2/1/2024"}
    ]);
    let color = json!({"field": "s", "type": "ordinal", "timeUnit": "yearmonth"});
    for mark in ["bar", "area"] {
        for (order, expected) in [
            (None, ["Feb 2024", "Dec 2023", "null"]),
            (Some("ascending"), ["null", "Dec 2023", "Feb 2024"]),
        ] {
            let mut encoding = with(xy("nominal"), "color", color.clone());
            if let Some(sort) = order {
                encoding["order"] = json!({"field": "s", "sort": sort});
            }
            let spec = parse(&unit(mark, rows.clone(), encoding));
            let drawn: Vec<_> = spec.series.iter().map(|series| &*series.name).collect();
            assert_eq!(drawn, expected, "{mark} {order:?}");
        }
    }
}

#[test]
fn filter_mode_drops_records_of_unstacked_areas() {
    let rows = json!([
        {"x": "a", "y": 1, "s": "p"}, {"x": "b", "y": null, "s": "p"}, {"x": "c", "y": 3, "s": "p"},
        {"x": "a", "y": 4, "s": "q"}, {"x": "b", "y": 5, "s": "q"}, {"x": "c", "y": 6, "s": "q"}
    ]);
    let mut spec = unit("area", rows, with(xy("nominal"), "color", COLOR()));
    spec["mark"] = json!({"type": "area", "invalid": "filter"});
    let error = vegalite::parse(&spec.to_string(), false).unwrap_err();
    assert!(error.contains("invalid"), "{error}");

    spec["encoding"]["y"]["stack"] = Value::Null;
    let parsed = parse(&spec);
    assert_eq!(
        values(&parsed),
        [
            [Some(1.0), None, Some(3.0)],
            [Some(4.0), Some(5.0), Some(6.0)]
        ]
    );
    let style = parsed.series[0].line_style.as_ref().unwrap();
    assert!(style.absent_categories[1]);
}

#[test]
fn strict_mode_accepts_the_mode_in_config() {
    let temporal = json!([
        {"x": "2024-01-01", "y": 1}, {"x": "2024-01-02", "y": null}, {"x": "2024-01-03", "y": 3}
    ]);
    for (rows, x) in [(hole(), "nominal"), (temporal, "temporal")] {
        for mark in ["line", "area", "trail", "bar", "point"] {
            for config in [
                json!({"mark": {"invalid": "filter"}}),
                json!({(mark): {"invalid": "filter"}}),
                json!({"mark": {"invalid": "filter"}, (mark): {"invalid": "filter"}}),
            ] {
                let mut spec = unit(mark, rows.clone(), xy(x));
                let plain = vegalite::parse(&spec.to_string(), true).map(|_| ());
                spec["config"] = config.clone();
                let strict = vegalite::parse(&spec.to_string(), true).map(|_| ());
                assert_eq!(strict, plain, "{mark} {x} {config}");
            }
        }
    }
}

#[test]
fn missing_colors_stack_in_data_order() {
    let row = |y: i32, s: Option<Value>| {
        let mut row = json!({"x": "p", "y": y});
        if let Some(s) = s {
            row["s"] = s;
        }
        row
    };
    for (rows, missing) in [
        (
            json!([
                row(1, None),
                row(2, Some(Value::Null)),
                row(4, Some(json!("a")))
            ]),
            ["undefined", "null"],
        ),
        (
            json!([
                row(1, Some(Value::Null)),
                row(2, None),
                row(4, Some(json!("a")))
            ]),
            ["null", "undefined"],
        ),
    ] {
        for mark in ["bar", "area"] {
            for (sort, expected) in [
                ("ascending", [missing[0], missing[1], "a"]),
                ("descending", ["a", missing[0], missing[1]]),
            ] {
                let mut encoding = with(xy("nominal"), "color", COLOR());
                encoding["order"] = json!({"field": "s", "sort": sort});
                let spec = parse(&unit(mark, rows.clone(), encoding));
                let names: Vec<_> = spec.series.iter().map(|series| &*series.name).collect();
                assert_eq!(names, expected, "{mark} {sort}");
            }
        }
    }
}

#[test]
fn untyped_aggregates_keep_a_continuous_size() {
    let sized = |hole: Value| {
        let rows = json!([{"v": 1, "k": "a"}, {"v": 2, "k": "b"}, {"v": hole, "k": "a"}]);
        let histogram = json!({"x": {"field": "v", "bin": true}, "y": {"aggregate": "count"}});
        let sum = json!({"x": {"aggregate": "sum", "field": "v"}, "y": {"field": "k"}});
        [histogram, sum].map(|encoding| {
            let spec = json!({"data": {"values": rows}, "mark": "bar", "encoding": encoding});
            let parsed = vegalite::parse(&spec.to_string(), false).unwrap();
            (parsed.width, parsed.height)
        })
    };
    assert_eq!(sized(Value::Null), sized(json!(2)));
}

#[test]
fn a_group_without_values_keeps_untyped_bars_horizontal() {
    let rows = json!([{"c": "a", "v": 1}, {"c": "b", "v": 3}, {"c": "c", "v": null}]);
    let nulls = json!([{"c": "a", "v": 1}, {"c": null, "v": 3}, {"c": null, "v": null}]);
    for (rows, labels) in [(rows, ["a", "b"]), (nulls, ["null", "a"])] {
        for op in ["sum", "mean", "min"] {
            for y in [
                json!({"field": "c"}),
                json!({"field": "c", "type": "nominal"}),
            ] {
                let encoding = json!({"x": {"aggregate": op, "field": "v"}, "y": y});
                let view = json!({"mark": "bar", "encoding": encoding});
                let mut spec = view.clone();
                spec["data"] = json!({"values": rows});
                let parsed = parse(&spec);
                assert!(
                    matches!(
                        parsed.kind,
                        fulgur_chart::ir::ChartKind::Bar {
                            horizontal: true,
                            ..
                        }
                    ),
                    "{spec}"
                );
                assert_eq!(parsed.categories, labels, "{spec}");
                for composed in ["layer", "hconcat"] {
                    parse(&json!({"data": {"values": rows}, composed: [view]}));
                }
            }
        }
    }
}

#[test]
fn untyped_numbers_on_a_category_axis_keep_the_missing_category() {
    let rows = json!([{"x": 2, "y": 10}, {"x": null, "y": 20}, {"x": 1, "y": 30}]);
    for mark in ["bar", "line", "area", "trail"] {
        let encoding =
            json!({"x": {"field": "x"}, "y": json!({"field": "y", "type": "quantitative"})});
        let spec = parse(&unit(mark, rows.clone(), encoding));
        assert_eq!(spec.categories, ["null", "1", "2"], "{mark}");
        assert_eq!(spec.series[0].values, [20.0, 30.0, 10.0], "{mark}");
    }
    let encoding = json!({"x": json!({"field": "y", "type": "quantitative"}), "y": {"field": "x"}});
    let mark = json!({"type": "bar", "orient": "horizontal"});
    let spec = parse(&json!({"data": {"values": rows}, "mark": mark, "encoding": encoding}));
    assert_eq!(spec.categories, ["null", "1", "2"]);
}

#[test]
fn a_sort_measure_may_hold_the_text_of_a_missing_category() {
    for (missing, text) in [(json!({"c": null}), "null"), (json!({}), "undefined")] {
        let mut first = missing;
        first["m"] = json!(text);
        first["y"] = json!(1);
        let rows = json!([first, {"c": "A", "m": "a", "y": 2}, {"c": "B", "m": "z", "y": 3}]);
        for (order, expected) in [
            ("ascending", ["A", text, "B"]),
            ("descending", ["B", text, "A"]),
        ] {
            let sort = json!({"field": "m", "op": "min", "order": order});
            let x = json!({"field": "c", "type": "nominal", "sort": sort});
            let spec = parse(&unit(
                "bar",
                rows.clone(),
                json!({"x": x, "y": json!({"field": "y", "type": "quantitative"})}),
            ));
            assert_eq!(spec.categories, expected, "{order}");
        }
    }
}

#[test]
fn a_descending_sort_keeps_the_data_order_of_missing_categories() {
    for (rows, expected) in [
        (
            json!([{"y": 1}, {"c": null, "y": 2}, {"c": "A", "y": 3}]),
            ["A", "undefined", "null"],
        ),
        (
            json!([{"c": "A", "y": 1}, {"c": null, "y": 2}, {"y": 3}]),
            ["A", "null", "undefined"],
        ),
    ] {
        for mark in ["bar", "line"] {
            let x = json!({"field": "c", "type": "nominal", "sort": "descending"});
            let spec = parse(&unit(
                mark,
                rows.clone(),
                json!({"x": x, "y": json!({"field": "y", "type": "quantitative"})}),
            ));
            assert_eq!(spec.categories, expected, "{mark}");
        }
    }
}

#[test]
fn a_time_unit_name_collides_even_without_its_source_field() {
    let rows = json!([{"d (month)": "Jan", "y": 1}, {"d (month)": "Feb", "y": 2}]);
    let encoding = json!({"x": {"field": "d", "timeUnit": "month"}, "y": json!({"field": "y", "type": "quantitative"})});
    let error = vegalite::parse(&unit("bar", rows, encoding).to_string(), false).unwrap_err();
    assert!(error.contains("collides"), "{error}");
}

#[test]
fn untyped_numbers_of_ranged_marks_stay_continuous() {
    let binned = json!([{"q": 1, "v": 5}, {"q": 12, "v": null}, {"q": 25, "v": 8}]);
    let ranged = json!([{"n": 1, "a": 1, "b": 4}, {"n": null, "a": 2, "b": 3},
        {"n": 2, "a": 5, "b": 9}]);
    let mut cases = Vec::new();
    for op in ["sum", "mean", "max"] {
        let [value, bin] = [
            json!({"aggregate": op, "field": "v"}),
            json!({"field": "q", "bin": true}),
        ];
        cases.push((&binned, "bar", json!({"x": value, "y": bin})));
        cases.push((&binned, "bar", json!({"x": bin, "y": value})));
    }
    let y = json!({"field": "a", "type": "quantitative"});
    for mark in ["bar", "rect", "area"] {
        let encoding = json!({"x": {"field": "n"}, "y": y, "y2": {"field": "b"}});
        cases.push((&ranged, mark, encoding));
    }
    for (rows, mark, encoding) in cases {
        let view = json!({"mark": mark, "encoding": encoding});
        parse(&unit(mark, rows.clone(), encoding));
        for composed in ["layer", "hconcat"] {
            parse(&json!({"data": {"values": rows}, composed: [view]}));
        }
    }
}
