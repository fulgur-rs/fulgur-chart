//! Chart.js `options.elements` and the root `backgroundColor` / `borderColor`.
//!
//! Each case parses a spec that sets element defaults and the same chart with the values
//! Chart.js 4.6.2 resolves written on the datasets themselves (checked with
//! `chart.getDatasetMeta(i).dataset.options` / `.data[0].options`), and expects one spec.

use fulgur_chart::frontend::chartjs;
use serde_json::{Value, json};

fn parse(spec: &Value, strict: bool) -> fulgur_chart::ir::ChartSpec {
    chartjs::parse(&spec.to_string(), strict).unwrap_or_else(|error| panic!("{error}\n{spec}"))
}

/// Both the JSON text and the decoded-value entry points, in both modes, give the
/// explicit chart. Specs are compared through `Debug` so missing values (NaN) compare
/// equal.
fn assert_resolves_to(with_defaults: Value, explicit: Value) {
    for strict in [false, true] {
        let expected = format!("{:?}", parse(&explicit, strict));
        let from_text = format!("{:?}", parse(&with_defaults, strict));
        assert_eq!(from_text, expected, "strict={strict}");
        let from_value = chartjs::parse_value(with_defaults.clone(), strict).unwrap();
        assert_eq!(
            format!("{from_value:?}"),
            expected,
            "parse_value strict={strict}"
        );
    }
}

#[test]
fn line_datasets_take_line_and_point_defaults_below_their_own_values() {
    let datasets = |a: Value, b: Value| json!([a, b]);
    let with_defaults = json!({
        "type": "line",
        "data": {"labels": ["a", "b", "c"], "datasets": datasets(
            json!({"label": "A", "data": [1, 3, 2]}),
            json!({"label": "B", "data": [2, 1, 3], "borderWidth": 6, "backgroundColor": "red"})
        )},
        "options": {
            "elements": {
                "line": {"borderColor": "green", "backgroundColor": "blue", "tension": 0.4,
                          "borderWidth": 5, "borderDash": [4, 2]},
                "point": {"radius": 8, "borderColor": "orange"}
            },
            "backgroundColor": "purple"
        }
    });
    // Chart.js: the line takes elements.line, the points elements.point and then the root
    // color; dataset B's own backgroundColor / borderWidth reach its points too.
    let explicit = json!({
        "type": "line",
        "data": {"labels": ["a", "b", "c"], "datasets": datasets(
            json!({"label": "A", "data": [1, 3, 2], "borderColor": "green",
                   "backgroundColor": "blue", "tension": 0.4, "borderWidth": 5,
                   "borderDash": [4, 2], "pointBackgroundColor": "purple",
                   "pointBorderColor": "orange", "pointBorderWidth": 1, "pointRadius": 8}),
            json!({"label": "B", "data": [2, 1, 3], "borderWidth": 6, "backgroundColor": "red",
                   "borderColor": "green", "tension": 0.4, "borderDash": [4, 2],
                   "pointBorderColor": "orange", "pointRadius": 8})
        )}
    });
    assert_resolves_to(with_defaults, explicit);
}

#[test]
fn point_colors_alone_turn_the_palette_off() {
    // Chart.js's Colors plugin stands down for any color in options.elements, so the line
    // itself takes the gray default.
    let with_defaults = json!({
        "type": "line",
        "data": {"labels": ["a", "b"], "datasets": [{"data": [1, 2]}]},
        "options": {"elements": {"point": {"backgroundColor": "red"}}}
    });
    let explicit = json!({
        "type": "line",
        "data": {"labels": ["a", "b"], "datasets": [{"data": [1, 2],
            "pointBackgroundColor": "red", "backgroundColor": "rgba(0,0,0,0.1)",
            "borderColor": "rgba(0,0,0,0.1)"}]}
    });
    assert_resolves_to(with_defaults, explicit);
}

#[test]
fn non_color_defaults_keep_the_palette() {
    let with_defaults = json!({
        "type": "line",
        "data": {"labels": ["a", "b", "c"], "datasets": [{"data": [1, null, 2]}, {"data": [2, 1, 3]}]},
        "options": {"elements": {"line": {"tension": 0.3, "spanGaps": 1, "stepped": "after"},
                                  "point": {"radius": 0, "pointStyle": "rect", "rotation": 45}}}
    });
    let dataset = |data: Value| {
        json!({"data": data, "tension": 0.3, "spanGaps": true, "stepped": "after",
               "pointRadius": 0, "pointStyle": "rect", "pointRotation": 45})
    };
    let explicit = json!({
        "type": "line",
        "data": {"labels": ["a", "b", "c"], "datasets": [dataset(json!([1, null, 2])), dataset(json!([2, 1, 3]))]}
    });
    assert_resolves_to(with_defaults, explicit);
}

#[test]
fn mixed_charts_give_each_dataset_its_own_element() {
    let with_defaults = json!({
        "type": "bar",
        "data": {"labels": ["a", "b"], "datasets": [
            {"type": "line", "data": [1, 2]},
            {"data": [2, 1]}
        ]},
        "options": {"elements": {
            "line": {"borderWidth": 6, "fill": true},
            "bar": {"backgroundColor": "teal", "borderRadius": 4, "borderSkipped": false}
        }}
    });
    let explicit = json!({
        "type": "bar",
        "data": {"labels": ["a", "b"], "datasets": [
            {"type": "line", "data": [1, 2], "borderWidth": 6, "fill": true,
             "pointBorderWidth": 1, "backgroundColor": "rgba(0,0,0,0.1)",
             "borderColor": "rgba(0,0,0,0.1)"},
            {"data": [2, 1], "backgroundColor": "teal", "borderRadius": 4,
             "borderSkipped": false, "borderColor": "rgba(0,0,0,0.1)"}
        ]}
    });
    assert_resolves_to(with_defaults, explicit);
}

#[test]
fn line_datasets_of_mixed_charts_take_steps_and_span_gaps() {
    // Chart.js resolves `elements.line` per dataset type, whatever the root type, so the
    // line dataset of a bar + line chart steps and spans its gap on either root.
    for root in ["line", "bar"] {
        let chart = |line: Value| {
            json!({"type": root, "data": {"labels": ["a", "b", "c"], "datasets": [
                {"type": "bar", "data": [1, 2, 3]},
                line
            ]}, "options": {"elements": {"line": {"stepped": "after", "spanGaps": true}}}})
        };
        let mut explicit = chart(json!({"type": "line", "data": [3, null, 1],
                                        "stepped": "after", "spanGaps": true}));
        explicit["options"] = json!({});
        assert_resolves_to(
            chart(json!({"type": "line", "data": [3, null, 1]})),
            explicit.clone(),
        );
        let spec = parse(&explicit, true);
        assert!(spec.series[1].span_gaps, "{root}");
        assert_eq!(
            spec.series[1].step_mode,
            Some(fulgur_chart::ir::StepMode::After),
            "{root}"
        );
        assert_eq!(spec.series[0].step_mode, None, "{root}");
    }
    // A bar root whose datasets all override to line draws a line chart.
    let chart = |line: Value| {
        json!({"type": "bar", "data": {"labels": ["a", "b", "c"], "datasets": [line]},
               "options": {"elements": {"line": {"stepped": "after", "spanGaps": true}}}})
    };
    let mut explicit = chart(json!({"type": "line", "data": [3, null, 1],
                                    "stepped": "after", "spanGaps": true}));
    explicit["options"] = json!({});
    assert_resolves_to(
        chart(json!({"type": "line", "data": [3, null, 1]})),
        explicit.clone(),
    );
    let spec = parse(&explicit, true);
    assert!(spec.series[0].span_gaps);
    assert_eq!(
        spec.series[0].step_mode,
        Some(fulgur_chart::ir::StepMode::After)
    );
}

#[test]
fn scatter_and_radar_lines_accept_disabled_line_defaults() {
    for spec in [
        json!({"type": "scatter", "data": {"datasets": [
            {"data": [{"x": 1, "y": 2}, {"x": 2, "y": 3}], "showLine": true}]},
            "options": {"elements": {"line": {"stepped": false, "spanGaps": false}}}}),
        json!({"type": "radar", "data": {"labels": ["a", "b", "c"], "datasets": [
            {"data": [1, 2, 3]}]},
            "options": {"elements": {"line": {"stepped": false, "spanGaps": false}}}}),
    ] {
        for strict in [false, true] {
            parse(&spec, strict);
        }
    }
}

#[test]
fn scatter_points_read_point_defaults_into_their_own_colors() {
    let with_defaults = json!({
        "type": "scatter",
        "data": {"datasets": [
            {"data": [{"x": 1, "y": 2}]},
            {"data": [{"x": 2, "y": 1}], "backgroundColor": "red"}
        ]},
        "options": {"elements": {"point": {"radius": 10, "backgroundColor": "green",
                                            "borderWidth": 2}}}
    });
    let explicit = json!({
        "type": "scatter",
        "data": {"datasets": [
            {"data": [{"x": 1, "y": 2}], "pointRadius": 10, "backgroundColor": "green",
             "borderWidth": 2, "borderColor": "rgba(0,0,0,0.1)"},
            {"data": [{"x": 2, "y": 1}], "backgroundColor": "red", "pointRadius": 10,
             "borderWidth": 2, "borderColor": "rgba(0,0,0,0.1)"}
        ]}
    });
    assert_resolves_to(with_defaults, explicit);
}

#[test]
fn bubbles_without_r_take_the_point_radius() {
    // Chart.js 4.6.2 draws `{x, y}` at the element radius (15) and keeps a datum's own `r`.
    let data = json!([{"x": 1, "y": 2}, {"x": 2, "y": 3, "r": 7}]);
    let with_defaults = json!({
        "type": "bubble",
        "data": {"datasets": [{"data": data}]},
        "options": {"elements": {"point": {"radius": 15}}}
    });
    let explicit = json!({
        "type": "bubble",
        "data": {"datasets": [{"data": data, "pointRadius": 15}]}
    });
    assert_resolves_to(with_defaults.clone(), explicit);
    let spec = parse(&with_defaults, true);
    assert_eq!(spec.series[0].point_radius, Some(15.0));
}

#[test]
fn arcs_take_arc_defaults_and_root_colors() {
    let with_defaults = json!({
        "type": "doughnut",
        "data": {"labels": ["a", "b"], "datasets": [{"data": [1, 2]}]},
        "options": {"elements": {"arc": {"borderWidth": 4, "offset": 10}}, "borderColor": "black"}
    });
    // The palette stands down; an arc's border has no gray default, but the root color
    // reaches it.
    let explicit = json!({
        "type": "doughnut",
        "data": {"labels": ["a", "b"], "datasets": [{"data": [1, 2], "borderWidth": 4,
            "offset": 10, "borderColor": "black", "backgroundColor": "rgba(0,0,0,0.1)"}]}
    });
    assert_resolves_to(with_defaults, explicit);
}

#[test]
fn null_and_dataset_values_win_over_defaults() {
    let with_defaults = json!({
        "type": "bar",
        "data": {"labels": ["a"], "datasets": [{"data": [1], "borderWidth": 2, "backgroundColor": "red"}]},
        "options": {"elements": {"bar": {"borderWidth": null, "backgroundColor": "blue"}}}
    });
    let explicit = json!({
        "type": "bar",
        "data": {"labels": ["a"], "datasets": [{"data": [1], "borderWidth": 2,
            "backgroundColor": "red", "borderColor": "rgba(0,0,0,0.1)"}]}
    });
    assert_resolves_to(with_defaults, explicit);
}

#[test]
fn strict_mode_rejects_unknown_element_keys_and_per_datum_arrays() {
    let base = |options: Value| {
        json!({"type": "line", "data": {"labels": ["a"], "datasets": [{"data": [1]}]}, "options": options})
            .to_string()
    };
    for (options, needle) in [
        (json!({"elements": {"rectangle": {}}}), "options.elements"),
        (
            json!({"elements": {"line": {"tensionn": 0.2}}}),
            "options.elements.line",
        ),
        (
            json!({"elements": {"point": {"radius": [1, 2]}}}),
            "options.elements.point.radius",
        ),
        (
            json!({"backgroundColor": ["red", "blue"]}),
            "options.backgroundColor",
        ),
        (json!({"elements": 7}), "options.elements"),
        (json!({"borderColor": 7}), "options.borderColor"),
        (json!({"elements": {"point": 7}}), "options.elements.point"),
    ] {
        let error = chartjs::parse(&base(options.clone()), true).unwrap_err();
        assert!(error.contains(needle), "{options}: {error}");
        // Outside strict mode the array is not a default.
        let spec = chartjs::parse(&base(options), false).unwrap();
        assert!(!spec.series.is_empty());
    }
    // Null element colors are unset in both modes.
    let nulls = json!({"type": "line", "data": {"labels": ["a"], "datasets": [{"data": [1]}]},
        "options": {"elements": {
            "point": {"backgroundColor": null, "borderColor": null},
            "line": {"backgroundColor": null, "borderColor": null}}}});
    let plain = json!({"type": "line", "data": {"labels": ["a"], "datasets": [{"data": [1]}]}});
    assert_resolves_to(nulls, plain);
    // A default a dataset value hides is still typed in strict mode.
    let hidden = json!({"type": "line", "data": {"labels": ["a"], "datasets": [
        {"data": [1], "borderDash": [2, 2]}]},
        "options": {"elements": {"line": {"borderDash": ["bad"]}}}});
    let error = chartjs::parse(&hidden.to_string(), true).unwrap_err();
    assert!(error.contains("options.elements"), "{error}");
    assert!(chartjs::parse(&hidden.to_string(), false).is_ok());
    // Chart types whose datasets read no element defaults keep rejecting them.
    let boxplot = json!({"type": "boxplot", "data": {"labels": ["a"], "datasets": [{"data": [[1, 2, 3]]}]},
                         "options": {"elements": {"bar": {"borderWidth": 1}}}});
    assert!(chartjs::parse(&boxplot.to_string(), true).is_err());
}

#[test]
fn element_defaults_match_the_published_schema() {
    let spec = json!({
        "type": "line",
        "data": {"labels": ["a"], "datasets": [{"data": [1]}]},
        "options": {
            "elements": {
                "point": {"radius": 3, "pointStyle": "triangle", "rotation": 10,
                          "backgroundColor": "red", "borderColor": "blue", "borderWidth": 1},
                "line": {"tension": 0.2, "fill": "origin", "stepped": true, "spanGaps": true,
                         "cubicInterpolationMode": "monotone", "borderCapStyle": "round",
                         "borderJoinStyle": "bevel", "borderDash": [2, 2], "borderDashOffset": 1},
                "bar": {"borderRadius": {"topLeft": 2}, "borderSkipped": "start"},
                "arc": {"offset": 2, "borderRadius": 3}
            },
            "backgroundColor": "red",
            "borderColor": "blue"
        }
    });
    serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(spec.clone()).unwrap();
    parse(&spec, true);
    let array = json!({"type": "line", "data": {"labels": ["a"], "datasets": [{"data": [1]}]},
                       "options": {"elements": {"point": {"radius": [1, 2]}}}});
    assert!(serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(array).is_err());
}

#[test]
fn defaults_cloned_into_many_datasets_are_bounded() {
    // A padded (still valid) root color cloned into 1,000 datasets would copy ~170 MB.
    let color = format!("{}red", " ".repeat(90_000));
    let datasets: Vec<Value> = (0..1000).map(|_| json!({"data": [1]})).collect();
    let spec = json!({
        "type": "line",
        "data": {"labels": ["a"], "datasets": datasets},
        "options": {"backgroundColor": color}
    });
    for strict in [false, true] {
        let error = chartjs::parse(&spec.to_string(), strict).unwrap_err();
        assert!(error.contains("would copy more than"), "{error}");
        let error = chartjs::parse_value(spec.clone(), strict).unwrap_err();
        assert!(error.contains("would copy more than"), "{error}");
    }
    // A few datasets with the same color stay within the budget.
    let few = json!({
        "type": "line",
        "data": {"labels": ["a"], "datasets": [{"data": [1]}, {"data": [2]}]},
        "options": {"backgroundColor": format!("{}red", " ".repeat(90_000))}
    });
    parse(&few, false);
}
