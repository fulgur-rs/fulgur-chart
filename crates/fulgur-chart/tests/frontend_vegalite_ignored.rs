//! The default mode rejects definitions that would change the drawn data if dropped.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartKind;
use serde_json::{Value, json};

fn unit(mark: &str, encoding: Value) -> Value {
    json!({
        "mark": mark,
        "data": {"values": [
            {"c": "a", "g": "p", "u": "s", "n": 1, "v": 10, "w": 3},
            {"c": "b", "g": "p", "u": "t", "n": 2, "v": 20, "w": 4}
        ]},
        "encoding": encoding
    })
}

fn xy(mark: &str) -> Value {
    let x = if matches!(mark, "point" | "circle" | "square") {
        json!({"field": "n", "type": "quantitative"})
    } else {
        json!({"field": "c", "type": "nominal"})
    };
    let mut encoding = match mark {
        "arc" => json!({
            "theta": {"field": "v", "type": "quantitative"},
            "color": {"field": "c", "type": "nominal"}
        }),
        "rect" => json!({
            "y": {"field": "u", "type": "nominal"},
            "color": {"field": "v", "type": "quantitative"}
        }),
        _ => json!({"y": {"field": "v", "type": "quantitative"}}),
    };
    if mark != "arc" {
        encoding["x"] = x;
    }
    unit(mark, encoding)
}

const MARKS: [&str; 9] = [
    "bar", "line", "area", "trail", "point", "circle", "square", "rect", "arc",
];

fn error(spec: Value) -> String {
    vegalite::parse_value(spec.clone(), false).expect_err(&spec.to_string())
}

fn accept(spec: Value) {
    if let Err(error) = vegalite::parse_value(spec.clone(), false) {
        panic!("{error}: {spec}");
    }
}

#[test]
fn unsupported_transforms_are_rejected_in_the_default_mode() {
    for mark in MARKS {
        accept(xy(mark));
        let mut spec = xy(mark);
        spec["transform"] = json!([{"extent": "v", "param": "e"}]);
        assert_eq!(
            error(spec),
            "transform[0].extent is not supported yet",
            "{mark}"
        );
        // Nothing to apply.
        for nothing in [json!([]), Value::Null] {
            let mut spec = xy(mark);
            spec["transform"] = nothing;
            accept(spec);
        }
    }
}

#[test]
fn facet_channels_need_a_field() {
    for mark in MARKS {
        for channel in ["row", "column", "facet"] {
            let mut spec = xy(mark);
            spec["encoding"][channel] = json!({"value": "g"});
            assert_eq!(
                error(spec),
                format!("encoding.{channel}.field must be the name of a field")
            );
            let mut spec = xy(mark);
            spec["encoding"][channel] = Value::Null;
            accept(spec);
        }
    }
}

#[test]
fn data_driven_channels_without_a_reader_are_rejected() {
    let field = json!({"field": "w", "type": "quantitative"});
    let test = json!({"condition": {"test": "datum.v > 10", "value": 1}, "value": 0});
    for mark in MARKS {
        let symbol = matches!(mark, "point" | "circle" | "square");
        for channel in ["fill", "stroke", "opacity", "fillOpacity", "strokeOpacity"] {
            // The side that `color` paints reads a field, and `fill` alone on a hollow
            // point does too.
            let side = if matches!(mark, "line" | "point") {
                "stroke"
            } else {
                "fill"
            };
            let paint = matches!(channel, "fill" | "stroke");
            let reads_field = if paint {
                channel == side || mark == "point"
            } else {
                symbol
            };
            let reads_test =
                symbol || (mark == "bar" && matches!(channel, "opacity" | "fillOpacity"));
            for (definition, read) in [
                (field.clone(), reads_field),
                (json!({"aggregate": "count"}), reads_field),
                (json!({"datum": 3}), false),
                (
                    test.clone(),
                    reads_test || (mark == "bar" && channel == "fill"),
                ),
            ] {
                if read {
                    continue;
                }
                let mut spec = xy(mark);
                spec["encoding"][channel] = definition;
                assert_eq!(
                    error(spec),
                    format!("encoding.{channel} from data is not supported on {mark} marks yet")
                );
            }
        }
    }
    for (mark, channel) in [
        ("bar", "size"),
        ("line", "size"),
        ("bar", "strokeWidth"),
        ("point", "strokeDash"),
    ] {
        let mut spec = xy(mark);
        spec["encoding"][channel] = field.clone();
        assert_eq!(
            error(spec),
            format!("encoding.{channel} from data is not supported on {mark} marks yet")
        );
    }
    for mark in ["point", "circle", "square"] {
        for channel in [
            "size",
            "opacity",
            "fillOpacity",
            "strokeOpacity",
            "strokeWidth",
            "angle",
        ] {
            for definition in [&field, &test] {
                let mut spec = xy(mark);
                spec["encoding"][channel] = definition.clone();
                accept(spec);
            }
        }
    }
}

#[test]
fn conditions_and_datums_on_read_channels_are_rejected() {
    for mark in ["bar", "line", "area", "trail", "point", "circle", "square"] {
        let mut spec = xy(mark);
        spec["encoding"]["color"] =
            json!({"condition": {"test": "datum.v > 10", "value": "red"}, "value": "blue"});
        if matches!(mark, "line" | "area" | "trail") {
            assert_eq!(
                error(spec),
                format!("encoding.color.condition is not supported on {mark} marks yet")
            );
        } else {
            accept(spec);
        }
        let mut spec = xy(mark);
        spec["encoding"]["color"] = json!({"datum": "p"});
        assert_eq!(
            error(spec),
            format!("encoding.color.datum is not supported on {mark} marks yet")
        );
    }
}

#[test]
fn position_options_that_move_the_data_are_rejected() {
    for (mark, channel, key, value) in [
        ("line", "y", "impute", json!({"value": 0})),
        ("line", "y", "stack", json!("zero")),
        ("point", "y", "stack", json!("center")),
        ("rect", "x", "aggregate", json!("max")),
        ("arc", "theta", "scale", json!({"range": [0, 3]})),
    ] {
        let mut spec = xy(mark);
        spec["encoding"][channel][key] = value;
        let error = error(spec);
        assert!(
            error.starts_with(&format!("encoding.{channel}.{key} ")),
            "{error}"
        );
    }
    for (mark, stack) in [
        ("line", Value::Null),
        ("line", json!(false)),
        ("area", Value::Null),
        ("area", json!(false)),
        ("area", json!("zero")),
        ("area", json!("normalize")),
        ("area", json!("center")),
        ("area", json!(true)),
        ("point", json!(true)),
    ] {
        let mut spec = xy(mark);
        spec["encoding"]["y"]["stack"] = stack;
        accept(spec);
    }
}

#[test]
fn an_area_without_a_stack_overlays_its_series() {
    let area = |stack: Value| {
        let mut spec = unit(
            "area",
            json!({
                "x": {"field": "c", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative", "stack": stack},
                "color": {"field": "g", "type": "nominal"}
            }),
        );
        spec["data"]["values"] = json!([
            {"c": "a", "g": "p", "v": 1}, {"c": "a", "g": "q", "v": 2},
            {"c": "b", "g": "p", "v": 3}, {"c": "b", "g": "q", "v": 4}
        ]);
        format!("{:?}", vegalite::parse_value(spec, false).unwrap())
    };
    assert_eq!(area(json!(false)), area(Value::Null));
    assert_ne!(area(json!(false)), area(json!("zero")));
}

#[test]
fn definitions_that_change_nothing_are_accepted() {
    // One aggregated value per position leaves nothing to stack.
    for (mark, stack) in [
        ("line", "zero"),
        ("point", "zero"),
        ("point", "center"),
        ("line", "center"),
        ("area", "normalize"),
    ] {
        let mut spec = xy(mark);
        spec["encoding"]["x"] = json!({"field": "n", "type": "quantitative"});
        if mark != "point" {
            spec["encoding"]["x"] = json!({"field": "c", "type": "nominal"});
        }
        spec["encoding"]["y"] =
            json!({"aggregate": "sum", "field": "v", "type": "quantitative", "stack": stack});
        accept(spec.clone());
        spec["encoding"]["color"] = json!({"field": "g", "type": "nominal"});
        if mark == "area" || (mark, stack) == ("point", "zero") {
            accept(spec.clone());
        } else {
            assert!(error(spec.clone()).starts_with("encoding.y.stack "));
        }
        // A color that a constant replaces does not split the stack.
        let constant = if mark == "area" { "fill" } else { "stroke" };
        spec["encoding"][constant] = json!({"value": "green"});
        accept(spec);
    }
    // Lines already run along x.
    for mark in ["line", "trail"] {
        let mut spec = xy(mark);
        spec["encoding"]["order"] = json!({"field": "c", "type": "nominal"});
        accept(spec.clone());
        spec["encoding"]["x"]["sort"] = json!("ascending");
        spec["encoding"]["x"]["bin"] = json!(false);
        accept(spec.clone());
        spec["encoding"]["order"]["sort"] = json!("descending");
        accept(spec.clone());
        // Derived for the order alone.
        for (key, value) in [("aggregate", json!("sum")), ("bin", json!(true))] {
            let mut derived = spec.clone();
            derived["encoding"]["order"][key] = value;
            assert!(error(derived).starts_with("encoding.order "));
        }
    }
    for (scale, accepted) in [
        (json!({"type": "linear", "zero": true}), true),
        (json!({"type": "sqrt"}), false),
        (json!({"zero": false}), false),
        (Value::Null, false),
    ] {
        let mut spec = xy("arc");
        spec["encoding"]["theta"]["scale"] = scale;
        assert_eq!(vegalite::parse_value(spec, false).is_ok(), accepted);
    }
}

#[test]
fn shared_properties_a_view_would_lose_are_rejected() {
    let spec = |shared: Value, own: Value| {
        json!({
            "data": {"values": [{"c": "a", "v": 1}, {"c": "a", "v": 4}, {"c": "b", "v": 2}]},
            "encoding": {"x": {"field": "c", "type": "nominal"}, "y": shared},
            "layer": [{"mark": "bar", "encoding": {"y": own}}]
        })
    };
    let shared = json!({"aggregate": "mean", "type": "quantitative"});
    assert_eq!(
        error(spec(shared.clone(), json!({"field": "v"}))),
        "layer[0].encoding.y does not inherit aggregate from the shared encoding yet: \
         repeat it in this view"
    );
    accept(spec(shared, json!({"aggregate": "mean", "field": "v"})));
    accept(spec(
        json!({"title": "shared", "type": "quantitative"}),
        json!({"field": "v", "type": "quantitative"}),
    ));
}

#[test]
fn shared_properties_that_spell_out_a_default_can_be_lost() {
    for (key, value) in [
        ("bin", json!(false)),
        ("bin", Value::Null),
        ("timeUnit", Value::Null),
        ("aggregate", Value::Null),
    ] {
        let mut shared = json!({"field": "n", "type": "quantitative"});
        shared[key] = value;
        accept(json!({
            "data": {"values": [{"n": 1, "v": 10}, {"n": 2, "v": 20}]},
            "encoding": {"x": shared, "y": {"field": "v", "type": "quantitative"}},
            "layer": [{"mark": "point", "encoding": {"x": {"field": "v", "type": "quantitative"}}}]
        }));
    }
}

#[test]
fn a_tooltip_only_matters_where_it_groups_the_records() {
    let spec = |key: &str, value: Value| {
        let mut shared = json!({"field": "v", "type": "quantitative"});
        shared[key] = value;
        let mut spec = xy("bar");
        let data = spec["data"].take();
        json!({
            "data": data,
            "encoding": {"tooltip": shared},
            "layer": [{"mark": "bar", "encoding": {
                "x": spec["encoding"]["x"], "y": spec["encoding"]["y"],
                "tooltip": {"field": "c", "type": "nominal"}
            }}]
        })
    };
    accept(spec(
        "condition",
        json!({"test": "datum.v > 10", "field": "w"}),
    ));
    assert!(error(spec("aggregate", json!("mean"))).contains("does not inherit aggregate"));
}

#[test]
fn a_color_that_a_constant_replaces_is_not_checked() {
    let condition = json!({"condition": {"test": "datum.v > 10", "value": "red"}, "value": "blue"});
    for (mark, channel) in [("area", "fill"), ("line", "stroke"), ("trail", "fill")] {
        let mut spec = xy(mark);
        spec["encoding"]["color"] = condition.clone();
        assert!(error(spec.clone()).contains("encoding.color.condition"));
        spec["encoding"][channel] = json!({"value": "green"});
        accept(spec.clone());

        // The constant may also come from the enclosing layer.
        let data = spec["data"].take();
        let constant = spec["encoding"].as_object_mut().unwrap().remove(channel);
        accept(json!({
            "data": data,
            "encoding": {channel: constant},
            "layer": [{"mark": mark, "encoding": spec["encoding"]}]
        }));
    }
    // The points on a line and the line on an area keep the color.
    for (mark, overlay, channel) in [("line", "point", "stroke"), ("area", "line", "fill")] {
        for color in [condition.clone(), json!({"datum": "A"})] {
            let mut spec = xy(mark);
            spec["mark"] = json!({"type": mark, overlay: true});
            spec["encoding"]["color"] = color;
            spec["encoding"][channel] = json!({"value": "green"});
            assert!(error(spec.clone()).contains("encoding.color."));
            let mut hidden = spec.clone();
            hidden["mark"][overlay] = json!(false);
            accept(hidden);
            // Unless a constant replaces it there too.
            let read = if overlay == "point" { "fill" } else { "stroke" };
            spec["encoding"][read] = json!({"value": "pink"});
            accept(spec);
        }
    }
    // A stroke does not replace the fill of a area.
    let mut spec = xy("area");
    spec["encoding"]["color"] = condition;
    spec["encoding"]["stroke"] = json!({"value": "green"});
    assert!(error(spec).contains("encoding.color.condition"));
}

#[test]
fn views_report_their_path_and_see_shared_encodings() {
    let shared = json!({
        "data": {"values": [{"c": "a", "v": 1, "w": 2}, {"c": "b", "v": 2, "w": 5}]},
        "encoding": {
            "x": {"field": "c", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"},
            "opacity": {"field": "w", "type": "quantitative"}
        },
        "layer": [{"mark": "bar", "encoding": {"opacity": null}}, {"mark": "line"}]
    });
    assert_eq!(
        error(shared.clone()),
        "layer[1].encoding.opacity from data is not supported on line marks yet"
    );
    // Vega-Lite has no facets inside a layer.
    let mut faceted = shared.clone();
    faceted["encoding"]["opacity"] = Value::Null;
    faceted["encoding"]["row"] = json!({"field": "c"});
    accept(faceted);
    let mut own = shared.clone();
    own["layer"][1]["encoding"] = json!({"opacity": {"value": 0.5}});
    accept(own);
    let mut child = shared;
    child["layer"][0]["transform"] = json!([{"extent": "v", "param": "e"}]);
    let nested = json!({"hconcat": [child]});
    assert_eq!(
        error(nested),
        "hconcat[0].layer[0].transform[0].extent is not supported yet"
    );
}

#[test]
fn a_donut_with_labels_is_checked_too() {
    let mut spec = json!({
        "data": {"values": [{"c": "a", "v": 1}, {"c": "b", "v": 2}]},
        "encoding": {
            "theta": {"field": "v", "type": "quantitative", "stack": true},
            "color": {"field": "c", "type": "nominal"}
        },
        "layer": [
            {"mark": {"type": "arc", "outerRadius": 80}},
            {"mark": {"type": "text", "radius": 90}, "encoding": {"text": {"field": "c"}}}
        ]
    });
    accept(spec.clone());
    spec["transform"] = json!([{"extent": "v", "param": "e"}]);
    assert_eq!(error(spec), "transform[0].extent is not supported yet");
}

#[test]
fn visual_and_interactive_definitions_stay_ignored() {
    for mark in MARKS {
        for (channel, definition) in [
            ("tooltip", json!({"field": "g"})),
            ("tooltip", json!([{"field": "g"}, {"field": "v"}])),
            ("href", json!({"field": "g"})),
            ("key", json!({"field": "g"})),
            ("description", json!({"field": "g"})),
            ("strokeWidth", json!({"value": 2})),
            (
                "opacity",
                json!({"condition": {"param": "p", "value": 1}, "value": 0.2}),
            ),
        ] {
            let mut spec = xy(mark);
            spec["params"] = json!([{"name": "p", "select": "interval"}]);
            spec["encoding"][channel] = definition;
            accept(spec);
        }
        let mut spec = xy(mark);
        spec["params"] = json!([{"name": "p", "select": "interval"}]);
        accept(spec);
    }
    // Channels that Vega-Lite itself drops from the mark.
    for (mark, channel) in [("area", "size"), ("rect", "size"), ("bar", "shape")] {
        let mut spec = xy(mark);
        spec["encoding"][channel] = json!({"field": "g", "type": "nominal"});
        accept(spec);
    }
}

fn heatmap_cells(values: Value, aggregate: Option<&str>, strict: bool) -> String {
    let mut spec = json!({
        "mark": "rect",
        "data": {"values": values},
        "encoding": {
            "x": {"field": "x", "type": "nominal"},
            "y": {"field": "y", "type": "nominal"},
            "color": {"field": "v", "type": "quantitative"}
        }
    });
    if let Some(aggregate) = aggregate {
        spec["encoding"]["color"]["aggregate"] = json!(aggregate);
    }
    let spec = vegalite::parse_value(spec, strict).unwrap();
    let ChartKind::VegaRect { cells, .. } = spec.kind else {
        panic!("expected a heatmap");
    };
    format!("{cells:?}")
}

#[test]
fn rect_colors_take_the_minimum_and_maximum() {
    let raw = json!([
        {"x": "a", "y": "k", "v": 3}, {"x": "a", "y": "k", "v": 9},
        {"x": "a", "y": "k", "v": 1}, {"x": "a", "y": "k", "v": 5},
        {"x": "b", "y": "k", "v": 4}, {"x": "c", "y": "k", "v": 6}
    ]);
    for (aggregate, cell) in [("min", 1), ("max", 9)] {
        let reduced = json!([
            {"x": "a", "y": "k", "v": cell},
            {"x": "b", "y": "k", "v": 4}, {"x": "c", "y": "k", "v": 6}
        ]);
        for strict in [false, true] {
            assert_eq!(
                heatmap_cells(raw.clone(), Some(aggregate), strict),
                heatmap_cells(reduced.clone(), None, strict)
            );
        }
    }
}
