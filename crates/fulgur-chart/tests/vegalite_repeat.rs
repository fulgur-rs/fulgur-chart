//! Vega-Lite `repeat` and the grid of a general `concat`. The expected numbers are those of
//! Vega-Lite 6.5.0 unless a test says otherwise.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::InputLimits;
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaCompositionNode as Node, VegaGridAlign};
use serde_json::{Value, json};

fn root(spec: &Value) -> Node {
    match parse(spec).kind {
        ChartKind::VegaComposition(root) => *root,
        _ => panic!("a composition is expected"),
    }
}

fn parse(spec: &Value) -> ChartSpec {
    // What the strict parser takes, the published schema takes too.
    serde_json::from_value::<fulgur_chart::schema::VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("{error}\n{spec}"));
    vegalite::parse_value(spec.clone(), true).unwrap_or_else(|error| panic!("{error}\n{spec}"))
}

fn error(spec: Value) -> String {
    let lenient = vegalite::parse_value(spec.clone(), false).unwrap_err();
    assert!(vegalite::parse_value(spec, true).is_err());
    lenient
}

fn children(node: &Node) -> &[Node] {
    match node {
        Node::Concat(concat) => &concat.children,
        Node::Layer(layer) => &layer.children,
        Node::Unit(_) => &[],
    }
}

fn data() -> Value {
    json!({"values": [{"k": "a", "v": 1, "w": 20}, {"k": "b", "v": 3, "w": 50}]})
}

fn point(x: Value, y: Value) -> Value {
    json!({"mark": "point", "width": 60, "height": 50, "encoding": {
        "x": {"field": x, "type": "quantitative"},
        "y": {"field": y, "type": "quantitative"},
    }})
}

/// The same drawing written with and without `repeat`.
fn assert_same(repeated: Value, written_out: Value) {
    let (mut repeated, mut written_out) = (repeated, written_out);
    repeated["data"] = data();
    written_out["data"] = data();
    let svg = |spec: &Value| {
        let scene = fulgur_chart::layout::build_scene(
            &parse(spec),
            &fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap(),
        );
        format!("{scene:?}")
    };
    assert_eq!(svg(&repeated), svg(&written_out));
}

#[test]
fn a_list_repeats_one_view_after_the_other() {
    assert_same(
        json!({"repeat": ["v", "w"], "spec": point(json!({"repeat": "repeat"}), json!("v"))}),
        json!({"align": "all", "concat": [
            point(json!("v"), json!("v")), point(json!("w"), json!("v")),
        ]}),
    );
}

#[test]
fn rows_and_columns_make_a_grid() {
    let spec = point(json!({"repeat": "column"}), json!({"repeat": "row"}));
    let views = [("v", "w"), ("w", "w"), ("v", "v"), ("w", "v")];
    let views: Vec<Value> = views.map(|(x, y)| point(json!(x), json!(y))).to_vec();
    let grid = json!({"align": "all", "columns": 2, "concat": views});
    assert_same(
        json!({"repeat": {"row": ["w", "v"], "column": ["v", "w"]}, "spec": spec}),
        grid.clone(),
    );
    // The fields decide the shape, and nested repeats keep the outer names.
    let nested = json!({"repeat": {"row": ["w", "v"]}, "columns": 5, "spec":
        {"repeat": {"column": ["v", "w"]}, "spec": spec}});
    let row = |y: &str| {
        json!({"align": "all", "columns": 2, "concat": [
            point(json!("v"), json!(y)), point(json!("w"), json!(y)),
        ]})
    };
    assert_same(
        nested,
        json!({"align": "all", "columns": 1, "concat": [row("w"), row("v")]}),
    );
}

#[test]
fn layers_repeat_inside_of_the_grid() {
    let line = |x: Value, y: Value| {
        json!({"mark": "line", "encoding": {
            "x": {"field": "k", "type": "nominal", "sort": {"field": x}},
            "y": {"field": y, "type": "quantitative"},
        }})
    };
    assert_same(
        json!({"repeat": {"layer": ["v", "w"]}, "spec": line(json!("v"), json!({"repeat": "layer"}))}),
        json!({"layer": [line(json!("v"), json!("v")), line(json!("v"), json!("w"))]}),
    );
    // The members of a grid mean nothing for layers.
    let layers = json!({"repeat": {"layer": ["v"]}, "columns": 2, "align": "each", "data": data(),
        "spec": line(json!("v"), json!({"repeat": "layer"}))});
    assert_eq!(children(&root(&layers)).len(), 1);
    let layer =
        |x: &str| json!({"layer": [line(json!(x), json!("v")), line(json!(x), json!("w"))]});
    assert_same(
        json!({"repeat": {"layer": ["v", "w"], "column": ["w", "v"]},
            "spec": line(json!({"repeat": "column"}), json!({"repeat": "layer"}))}),
        json!({"align": "all", "concat": [layer("w"), layer("v")], "columns": 2}),
    );
}

#[test]
fn the_data_of_the_repeated_view_is_used_once() {
    let mut spec = point(json!({"repeat": "repeat"}), json!("v"));
    spec["data"] = data();
    let root = root(&json!({"data": {"values": []}, "repeat": ["v", "w"], "spec": spec}));
    assert_eq!(children(&root).len(), 2);
    // 200 copies of these records would exceed the budget for copied values.
    let rows: Vec<Value> = (0..4_000).map(|v| json!({"v": v, "w": v})).collect();
    spec["data"] = json!({"values": rows});
    let views = json!({"repeat": vec!["v"; 200], "spec": spec});
    vegalite::parse_value(views, true).expect("the records are not copied");
    // `null` leaves the outer data to the view, as in Vega-Lite.
    let mut plain = point(json!({"repeat": "repeat"}), json!("v"));
    let without = json!({"repeat": ["v", "w"], "spec": plain});
    plain["data"] = Value::Null;
    assert_same(json!({"repeat": ["v", "w"], "spec": plain}), without);
}

#[test]
fn wrong_repeats_are_errors() {
    let spec = point(json!({"repeat": "column"}), json!("v"));
    let cases = [
        (
            json!({"repeat": ["v"], "spec": spec}),
            "encoding.x.field.repeat names nothing",
        ),
        (json!({"repeat": ["v"]}), "spec must be a view to repeat"),
        (
            json!({"repeat": [], "spec": spec}),
            "repeat must be a non-empty array",
        ),
        (
            json!({"repeat": [1], "spec": spec}),
            "repeat must be a non-empty array",
        ),
        (
            json!({"repeat": "v", "spec": spec}),
            "repeat must be an array",
        ),
        (
            json!({"repeat": {}, "spec": spec}),
            "repeat must be an array",
        ),
        (
            json!({"repeat": {"rows": ["v"]}, "spec": spec}),
            "unknown key: repeat.rows",
        ),
        (
            json!({"repeat": {"row": "v"}, "spec": spec}),
            "repeat.row must be a non-empty array",
        ),
        (
            json!({"repeat": {"row": null}, "spec": spec}),
            "repeat.row must be a non-empty array",
        ),
        (
            json!({"repeat": ["v"], "spec": spec, "hconcat": [spec]}),
            "repeat cannot be combined with hconcat",
        ),
    ];
    for (spec, expected) in cases {
        let error = error(spec);
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn repeats_stay_within_the_view_and_copy_limits() {
    let names = vec!["v"; 100];
    let spec = point(json!({"repeat": "row"}), json!("v"));
    let many = json!({"repeat": {"row": names, "column": names}, "spec": spec});
    assert!(error(many).contains("max_vega_composition_views (256)"));
    // Nested repeats multiply before any view is reached.
    let mut nested = json!({"layer": []});
    for _ in 0..12 {
        nested = json!({"repeat": names, "spec": nested});
    }
    let started = std::time::Instant::now();
    error(nested);
    assert!(started.elapsed().as_secs() < 20);
    // Records inside of the repeated layers are copied for each view.
    let rows: Vec<Value> = (0..15_000).map(|v| json!({"v": v, "w": v})).collect();
    let mut inner = point(json!("v"), json!("v"));
    inner["data"] = json!({"values": rows});
    let copied = json!({"repeat": vec!["v"; 200], "spec": {"layer": [inner]}});
    assert!(error(copied).contains("repeated views hold more than"));
    let limits = InputLimits {
        max_vega_composition_views: 2,
        ..InputLimits::default()
    };
    let three = json!({"repeat": ["v", "v", "v"], "spec": point(json!("v"), json!("v"))});
    assert!(vegalite::parse_value_with_limits(three, true, &limits).is_err());
}

fn views() -> Vec<Value> {
    [(80, 100), (60, 150), (120, 40), (50, 60), (90, 70)]
        .map(|(width, height)| {
            json!({"mark": "point", "width": width, "height": height, "encoding": {
                "x": {"field": "v", "type": "quantitative"},
                "y": {"field": "w", "type": "quantitative"},
            }})
        })
        .to_vec()
}

#[test]
fn the_grid_members_are_read() {
    let grid = |members: Value| {
        let mut spec = members;
        spec["data"] = data();
        spec["concat"] = Value::Array(views());
        match root(&spec) {
            Node::Concat(concat) => concat.layout,
            _ => panic!("a concat is expected"),
        }
    };
    let plain = grid(json!({}));
    assert!(plain.is_row() && !plain.flush);
    assert_eq!((plain.spacing.row, plain.spacing.column), (20.0, 20.0));
    assert_eq!(plain.align.row, VegaGridAlign::Each);
    // Vega takes 0 columns for none given.
    assert!(grid(json!({"columns": 0})).is_row());
    let sides = grid(json!({
        "columns": 1, "bounds": "flush",
        "spacing": {"row": 5}, "align": {"column": "all"}, "center": {"row": true},
        "config": {"concat": {"spacing": 40, "columns": 3}},
    }));
    assert!(sides.is_column() && sides.flush);
    assert_eq!((sides.spacing.row, sides.spacing.column), (5.0, 40.0));
    assert_eq!(sides.align.row, VegaGridAlign::None);
    assert_eq!(sides.align.column, VegaGridAlign::All);
    assert_eq!((sides.center.row, sides.center.column), (true, false));
    let config = grid(json!({"config": {"concat": {"spacing": 4, "columns": 3}}}));
    assert_eq!(config.columns_of(5), 3);
    assert_eq!(config.spacing.row, 4.0);

    for operator in ["hconcat", "vconcat"] {
        let mut spec = json!({"data": data(), "align": "all", "center": {"row": true},
            "spacing": {"column": 3}});
        spec[operator] = Value::Array(views());
        root(&spec);
    }

    for (members, expected) in [
        (json!({"columns": -1}), "columns must be a whole number"),
        (json!({"columns": 1.5}), "columns must be a whole number"),
        (
            json!({"spacing": -1}),
            "spacing must be finite, non-negative",
        ),
        (json!({"spacing": {"rows": 1}}), "spacing.rows"),
        (json!({"align": "left"}), "align must be"),
        (json!({"center": 1}), "center must be a boolean"),
        (json!({"bounds": "none"}), "bounds must be"),
        (
            json!({"config": {"concat": {"columns": "2"}}}),
            "config.concat.columns",
        ),
        (
            json!({"config": {"concat": 2}}),
            "config.concat must be an object",
        ),
    ] {
        let mut spec = members;
        spec["data"] = data();
        spec["concat"] = Value::Array(views());
        let error = error(spec);
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn an_untyped_aggregate_has_a_continuous_axis() {
    let bars = json!({"mark": "bar", "encoding": {
        "x": {"field": "k"}, "y": {"aggregate": "count"},
    }});
    for operator in ["layer", "hconcat", "concat"] {
        let mut spec = json!({"data": data()});
        spec[operator] = json!([bars]);
        let root = root(&spec);
        let Node::Unit(leaf) = &children(&root)[0] else {
            panic!("a unit is expected")
        };
        assert_eq!(
            (leaf.spec.width, leaf.spec.height),
            (40.0, 300.0),
            "{operator}"
        );
    }
}

#[test]
fn the_repeat_example_draws_four_views() {
    let example = include_str!("../../../examples/specs/vegalite-repeat.json");
    let root = root(&serde_json::from_str(example).unwrap());
    assert_eq!(children(&root).len(), 4);
}

#[test]
fn more_columns_than_views_make_one_row() {
    let concat = json!([point(json!("v"), json!("w")), point(json!("w"), json!("v"))]);
    // The number is only data of the spec: nothing may be allocated for it.
    for columns in [2_u64, 3, 1_000_000_000_000, u64::MAX] {
        for align in ["all", "each", "none"] {
            let row = json!({"align": align, "concat": concat});
            let mut wide = row.clone();
            wide["columns"] = json!(columns);
            assert_same(wide, row.clone());
            let mut config = row.clone();
            config["config"] = json!({"concat": {"columns": columns}});
            assert_same(config, row);
        }
    }
}

#[test]
fn the_last_column_ends_with_its_view() {
    // Two columns as wide as the largest view would pass the limit of 32768.
    let view = |width: u32| {
        json!({
            "data": data(),
            "width": width,
            "mark": "point",
            "encoding": {
                "x": {"field": "v", "type": "quantitative"},
                "y": {"field": "w", "type": "quantitative"},
            },
        })
    };
    let node = root(&json!({"align": "all", "concat": [view(20_000), view(100)]}));
    let Node::Concat(concat) = node else {
        panic!("not a grid");
    };
    assert_eq!(concat.width, 20_120.0);
}
