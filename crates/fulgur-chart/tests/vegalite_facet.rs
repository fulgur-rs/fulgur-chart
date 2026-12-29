//! Vega-Lite `facet` and the `row`, `column` and `facet` channels. The expected numbers are
//! those of Vega-Lite 6.5.0 with Vega 6.4.6 unless a test says otherwise.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::guard::InputLimits;
use fulgur_chart::ir::{
    ChartKind, ChartSpec, VegaCompositionNode as Node, VegaConcatNode, VegaFacet,
};
use fulgur_chart::scene::{Prim, Scene};
use serde_json::{Value, json};

fn parse(spec: &Value) -> ChartSpec {
    // What the strict parser takes, the published schema takes too.
    serde_json::from_value::<fulgur_chart::schema::VegaLiteSpec>(spec.clone())
        .unwrap_or_else(|error| panic!("{error}\n{spec}"));
    vegalite::parse_value(spec.clone(), true).unwrap_or_else(|error| panic!("{error}\n{spec}"))
}

fn grid(spec: &Value) -> VegaConcatNode {
    match parse(spec).kind {
        ChartKind::VegaComposition(root) => match *root {
            Node::Concat(concat) => *concat,
            _ => panic!("a grid is expected"),
        },
        _ => panic!("a composition is expected"),
    }
}

fn facet(spec: &Value) -> VegaFacet {
    *grid(spec).facet.expect("a facet is expected")
}

fn error(spec: Value) -> String {
    let lenient = vegalite::parse_value(spec.clone(), false).unwrap_err();
    assert!(vegalite::parse_value(spec, true).is_err());
    lenient
}

fn scene(spec: &Value) -> Scene {
    fulgur_chart::layout::build_scene(
        &parse(spec),
        &fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap(),
    )
}

/// The texts of a drawing with their anchors on the canvas.
fn texts(scene: &Scene) -> Vec<(String, f64, f64)> {
    fn walk(items: &[Prim], (dx, dy): (f64, f64), out: &mut Vec<(String, f64, f64)>) {
        for item in items {
            match item {
                Prim::Text { content, x, y, .. } => out.push((content.clone(), x + dx, y + dy)),
                Prim::StyledText(text) => {
                    out.push((text.content.clone(), text.x + dx, text.y + dy));
                }
                Prim::Group {
                    translate_x,
                    translate_y,
                    children,
                    ..
                } => walk(children, (dx + translate_x, dy + translate_y), out),
                Prim::StrokeStyle { children, .. } => walk(children, (dx, dy), out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&scene.items, (0.0, 0.0), &mut out);
    out
}

fn data() -> Value {
    json!({"values": [
        {"g": "b", "h": "y", "v": 10, "w": 5},
        {"g": "a", "h": "x", "v": 20, "w": 15},
        {"g": "b", "h": "x", "v": 30, "w": 20},
        {"g": "c", "h": "y", "v": 40, "w": 10},
    ]})
}

fn view() -> Value {
    json!({"mark": "point", "width": 60, "height": 40, "encoding": {
        "x": {"field": "v", "type": "quantitative", "axis": {"title": null, "tickCount": 2}},
        "y": {"field": "w", "type": "quantitative", "axis": {"title": null, "tickCount": 2}},
    }})
}

fn nominal(field: &str) -> Value {
    json!({"field": field, "type": "nominal"})
}

/// `definition` with `members`.
fn with(mut definition: Value, members: Value) -> Value {
    let members = members.as_object().unwrap().clone();
    definition.as_object_mut().unwrap().extend(members);
    definition
}

fn facets(facet: Value) -> Value {
    json!({"data": data(), "facet": facet, "spec": view()})
}

/// The labels of the columns.
fn columns(definition: Value) -> Vec<String> {
    let facet = facet(&facets(json!({"column": definition})));
    facet.column.unwrap().label.texts
}

// --- The parts -----------------------------------------------------------------------------

#[test]
fn rows_and_columns_divide_the_data() {
    let grid = grid(&facets(
        json!({"row": nominal("g"), "column": nominal("h")}),
    ));
    let facet = grid.facet.unwrap();
    // `a` has no `y`, `c` no `x`.
    assert_eq!(
        facet.cells,
        [Some(0), None, Some(1), Some(2), None, Some(3)]
    );
    assert_eq!(grid.children.len(), 4);
    assert_eq!(grid.layout.columns_of(6), 2);
    let (row, column) = (facet.row.unwrap(), facet.column.unwrap());
    assert_eq!(row.label.texts, ["a", "b", "c"]);
    assert_eq!(row.title.unwrap().texts, ["g"]);
    assert_eq!(column.label.texts, ["x", "y"]);
    assert_eq!(facet.facet, None);
}

#[test]
fn channels_are_facets_of_their_view() {
    let same = |channels: Value, members: Value, operator: Value| {
        let mut unit = with(view(), members);
        unit["data"] = data();
        unit["encoding"] = with(unit["encoding"].take(), channels);
        assert_eq!(scene(&unit), scene(&operator), "{unit}");
    };
    same(
        json!({"row": nominal("g"), "column": nominal("h")}),
        json!({}),
        facets(json!({"row": nominal("g"), "column": nominal("h")})),
    );
    let wrapped = with(facets(nominal("g")), json!({"columns": 2, "spacing": 3}));
    same(
        json!({"facet": with(nominal("g"), json!({"columns": 2, "spacing": 3}))}),
        json!({}),
        wrapped.clone(),
    );
    same(
        json!({"facet": nominal("g")}),
        json!({"config": {"facet": {"columns": 2, "spacing": 3}}}),
        wrapped,
    );
    same(
        json!({"row": with(nominal("g"), json!({"spacing": 7, "align": "each", "center": true}))}),
        json!({}),
        with(
            facets(json!({"row": nominal("g")})),
            json!({"spacing": {"row": 7}, "align": {"row": "each"}, "center": {"row": true}}),
        ),
    );
    // Vega-Lite drops `facet` beside `row`.
    same(
        json!({"row": nominal("g"), "facet": nominal("h")}),
        json!({}),
        facets(json!({"row": nominal("g")})),
    );
}

#[test]
fn facets_stand_in_concatenations() {
    let mut inner = facets(json!({"column": nominal("g")}));
    inner.as_object_mut().unwrap().remove("data");
    let root = grid(&json!({"data": data(), "vconcat": [inner, view()]}));
    let Node::Concat(first) = &root.children[0] else {
        panic!("a facet is expected")
    };
    assert_eq!(first.children.len(), 3);
}

#[test]
fn parts_are_sorted() {
    assert_eq!(columns(nominal("g")), ["a", "b", "c"]);
    let sorted = |sort: Value| columns(with(nominal("g"), json!({"sort": sort})));
    assert_eq!(sorted(json!("descending")), ["c", "b", "a"]);
    assert_eq!(sorted(json!(["c", "a"])), ["c", "a", "b"]);
    assert_eq!(
        sorted(json!({"field": "v", "op": "max", "order": "descending"})),
        ["c", "b", "a"]
    );
    assert_eq!(sorted(json!({"field": "w"})), ["b", "c", "a"]);
    assert_eq!(
        sorted(json!({"op": "count", "order": "descending"}))[0],
        "b"
    );
}

#[test]
fn labels_name_the_values() {
    let label = |definition: Value| columns(definition);
    let header =
        |definition: Value, header: Value| label(with(definition, json!({"header": header})));
    let number = json!({"field": "v", "type": "ordinal"});
    assert_eq!(label(number.clone()), ["10", "20", "30", "40"]);
    assert_eq!(header(number.clone(), json!({"format": ".1f"}))[0], "10.0");
    assert_eq!(
        header(
            number,
            json!({"labelExpr": "'n' + (datum.value / 10) + datum.label"})
        )[1],
        "n220"
    );
    // At most 6 bins for a row or column.
    let binned = json!({"field": "v", "type": "quantitative", "bin": true});
    assert_eq!(label(binned), ["10 – 15", "20 – 25", "30 – 35", "35 – 40"]);
    let dates = |definition: Value| {
        let mut spec = facets(json!({"column": definition}));
        spec["data"]["values"] = json!([
            {"d": "2026-03-01", "v": 1, "w": 1}, {"d": "2025-03-09", "v": 1, "w": 1},
            {"d": null, "v": 1, "w": 1},
        ]);
        facet(&spec).column.unwrap().label.texts
    };
    assert_eq!(
        dates(json!({"field": "d", "type": "ordinal", "timeUnit": "year"})),
        ["null", "2025", "2026"]
    );
    assert_eq!(
        dates(json!({"field": "d", "type": "temporal"}))[1..],
        ["Mar 09, 2025", "Mar 01, 2026"]
    );
}

#[test]
fn parts_without_a_drawn_record_do_not_exist() {
    let mut spec = facets(json!({"column": nominal("g")}));
    spec["data"]["values"][3]["v"] = Value::Null;
    assert_eq!(facet(&spec).column.unwrap().label.texts, ["a", "b"]);
    // A line keeps the record as a gap.
    spec["spec"]["mark"] = json!("line");
    spec["spec"]["encoding"]["x"] = nominal("h");
    spec["spec"]["encoding"]["y"]["field"] = json!("v");
    assert_eq!(facet(&spec).column.unwrap().label.texts, ["a", "b", "c"]);
}

#[test]
fn the_default_type_decides_which_parts_exist() {
    let labels = |x: Value| {
        let spec = json!({
            "data": {"values": [
                {"g": "a", "v": 1, "w": 2}, {"g": "a", "v": 3, "w": 4}, {"g": "b", "v": null, "w": 5},
            ]},
            "mark": "point",
            "encoding": {
                "x": x,
                "y": {"field": "w", "type": "ordinal"},
                "column": nominal("g"),
            },
        });
        facet(&spec).column.unwrap().label.texts
    };
    // A summary is a number, and a plain field without a type is nominal.
    assert_eq!(labels(json!({"field": "v", "aggregate": "mean"})), ["a"]);
    assert_eq!(labels(json!({"field": "v", "type": "quantitative"})), ["a"]);
    assert_eq!(labels(json!({"field": "v"})), ["a", "b"]);
}

#[test]
fn parts_of_marks_with_several_continuous_channels() {
    let labels = |rows: Value, encoding: Value| {
        let mut encoding = encoding;
        encoding["column"] = nominal("g");
        let spec = json!({"data": {"values": rows}, "mark": "point", "encoding": encoding});
        facet(&spec).column.unwrap().label.texts
    };
    let mean = |field: &str| json!({"field": field, "type": "quantitative", "aggregate": "mean"});
    // The two means of a point can come from different records, but of the same point.
    let rows = json!([
        {"g": "a", "k": 1, "x": 3, "y": null}, {"g": "a", "k": 1, "x": null, "y": 4},
        {"g": "b", "k": 1, "x": 3, "y": null}, {"g": "b", "k": 2, "x": null, "y": 4},
        {"g": "c", "k": 1, "x": 1, "y": 2}, {"g": "d", "k": 1, "x": null, "y": null},
    ]);
    let means = json!({"x": mean("x"), "y": mean("y")});
    assert_eq!(labels(rows.clone(), means.clone()), ["a", "b", "c"]);
    let mut by_color = means;
    by_color["color"] = nominal("k");
    assert_eq!(labels(rows, by_color), ["a", "c"]);

    // A sample deviation needs two records.
    let rows = json!([
        {"g": "a", "x": 3, "k": 1}, {"g": "a", "x": 1, "k": 1}, {"g": "b", "x": 3, "k": 1},
        {"g": "b", "x": null, "k": 1}, {"g": "c", "x": 3, "k": 1}, {"g": "c", "x": 1, "k": 2},
    ]);
    for (op, parts) in [
        ("stdev", vec!["a"]),
        ("variance", vec!["a"]),
        ("stderr", vec!["a"]),
        ("stdevp", vec!["a", "b", "c"]),
    ] {
        let x = json!({"field": "x", "type": "quantitative", "aggregate": op});
        let y = json!({"field": "k", "type": "ordinal"});
        assert_eq!(labels(rows.clone(), json!({"x": x, "y": y})), parts, "{op}");
    }

    // `argmax` takes the value of one record, here without x in the part b.
    let rows = json!([
        {"g": "a", "x": 3, "y": 5, "z": null}, {"g": "a", "x": null, "y": 1, "z": 2},
        {"g": "b", "x": null, "y": 5, "z": 4}, {"g": "b", "x": 3, "y": 1, "z": 4},
    ]);
    let argmax = json!({"field": "x", "type": "quantitative", "aggregate": {"argmax": "y"}});
    assert_eq!(labels(rows, json!({"x": argmax, "y": mean("z")})), ["a"]);

    let rows = json!([
        {"g": "a", "x": 3, "y": 1, "o": 0.5}, {"g": "b", "x": 1, "y": 2, "o": null},
    ]);
    for channel in ["opacity", "fillOpacity", "strokeOpacity", "angle"] {
        let mut encoding = json!({
            "x": {"field": "x", "type": "quantitative"}, "y": {"field": "y", "type": "quantitative"},
        });
        encoding[channel] =
            json!({"field": "o", "type": "quantitative", "scale": {"domain": [0, 1]}});
        assert_eq!(labels(rows.clone(), encoding), ["a"], "{channel}");
    }
    // Circles do not turn.
    let circles = json!({
        "data": {"values": rows}, "mark": "circle",
        "encoding": {
            "x": {"field": "x", "type": "quantitative"}, "y": {"field": "y", "type": "quantitative"},
            "angle": {"field": "o", "type": "quantitative", "scale": {"domain": [0, 1]}},
            "column": nominal("g"),
        },
    });
    assert_eq!(facet(&circles).column.unwrap().label.texts, ["a", "b"]);
}

#[test]
fn header_texts_and_fonts_stay_within_the_limits() {
    let parse = |header: Value, limits: InputLimits| {
        let mut column = nominal("g");
        column["header"] = header;
        let spec = facets(json!({"column": column}));
        vegalite::parse_value_with_limits(spec, true, &limits).map(drop)
    };
    let short = || InputLimits {
        max_label_bytes: 16,
        ..InputLimits::default()
    };
    assert_eq!(parse(json!({"title": "sixteen letters."}), short()), Ok(()));
    let long = "a title of 20 bytes.";
    for (header, name) in [
        (json!({"title": long}), "text"),
        (json!({"labelExpr": format!("'{long}'")}), "text"),
        (json!({"labelFont": long}), "font"),
        (json!({"titleFont": long}), "font"),
    ] {
        let error = parse(header, short()).unwrap_err();
        let expected = format!("facet header {name} length 20 bytes exceeds limit 16");
        assert!(error.contains(&expected), "{error}");
    }

    // The font is written on every label, and labels at the side on every view.
    let few = |max_total_text_bytes| InputLimits {
        max_total_text_bytes,
        ..InputLimits::default()
    };
    // An ellipsis of 3 bytes for each of the 3 labels.
    let cut = |limit: f64| json!({"title": null, "labelFont": "A", "labelLimit": limit});
    let size = |limit: f64| (0..2_000).find(|bytes| parse(cut(limit), few(*bytes)).is_ok());
    assert_eq!(size(0.1), size(0.0).map(|bytes| bytes + 9));
    let font = json!({"title": null, "labelFont": "f".repeat(100)});
    assert_eq!(parse(font.clone(), few(1_000)), Ok(()));
    let error = parse(font, few(150)).unwrap_err();
    assert!(
        error.contains("exceed max_total_text_bytes (150)"),
        "{error}"
    );
}

#[test]
fn a_filter_of_invalid_values_removes_parts() {
    let rows = json!({"values": [
        {"g": "a", "m": 1, "v": 3}, {"g": "a", "m": 2, "v": null}, {"g": "b", "m": 1, "v": null},
        {"g": "c", "m": 1, "v": 4}, {"g": "c", "m": 2, "v": 2},
    ]});
    let sorted = |mark: Value, layers: usize, sort: Value| {
        let view = json!({"mark": mark, "encoding": {
            "x": {"field": "m", "type": "ordinal", "sort": sort},
            "y": {"field": "v", "type": "quantitative"},
        }});
        let view = match layers {
            0 => view,
            count => json!({"layer": vec![view; count]}),
        };
        let spec = json!({"data": rows, "facet": {"column": nominal("g")}, "spec": view});
        // The published schema does not have `invalid` yet.
        match vegalite::parse_value(spec, true).unwrap().kind {
            ChartKind::VegaComposition(root) => match *root {
                Node::Concat(concat) => concat.facet.unwrap().column.unwrap().label.texts,
                _ => panic!("a grid is expected"),
            },
            _ => panic!("a composition is expected"),
        }
    };
    let names = |mark: Value, layers: usize| sorted(mark, layers, json!("ascending"));
    let filtered = |mark: &str| json!({"type": mark, "invalid": "filter"});
    assert_eq!(names(json!("line"), 0), ["a", "b", "c"]);
    assert_eq!(names(filtered("line"), 0), ["a", "c"]);
    // One layer is like the view itself, and several filter their own records.
    assert_eq!(names(filtered("line"), 1), ["a", "c"]);
    assert_eq!(names(json!("point"), 1), ["a", "c"]);
    assert_eq!(names(json!("point"), 2), ["a", "b", "c"]);
    // Vega-Lite filters within the parts when a scale has an order of its own or the mark
    // has points.
    assert_eq!(names(json!("bar"), 0), ["a", "c"]);
    assert_eq!(sorted(json!("bar"), 0, json!("-y")), ["a", "b", "c"]);
    let dotted = json!({"type": "line", "invalid": "filter", "point": true});
    assert_eq!(names(dotted, 0), ["a", "b", "c"]);
    // An area is stacked before the filter, which leaves zeros in all parts.
    assert_eq!(names(filtered("area"), 0), ["a", "b", "c"]);
}

#[test]
fn parts_exist_without_a_layer_that_draws_them() {
    let q = |field: &str| json!({"field": field, "type": "quantitative"});
    let own = json!({"data": {"values": [{"p": 1, "r": 2}]}, "mark": "point",
        "encoding": {"x": q("p"), "y": q("r")}});
    let spec = json!({"data": data(), "facet": {"column": nominal("g")}, "spec": {"layer": [own]}});
    assert_eq!(facet(&spec).column.unwrap().label.texts, ["a", "b", "c"]);
    assert_eq!(grid(&spec).children.len(), 3);
}

#[test]
fn layers_with_their_own_data_repeat_in_every_part() {
    let mut spec = facets(json!({"column": nominal("g")}));
    let mut own = view();
    own["data"] = json!({"values": [{"v": 1, "w": 1}, {"v": 2, "w": 1}]});
    spec["spec"] = json!({"layer": [view(), own]});
    assert_eq!(grid(&spec).children.len(), 3);
}

#[test]
fn transforms_read_the_records_of_one_part() {
    let sums = |transform: Value| {
        let mut spec = facets(json!({"column": nominal("h")}));
        spec["spec"]["transform"] = transform;
        spec["spec"]["encoding"]["y"]["field"] = json!("sum");
        spec["spec"]["encoding"]["y"]["axis"]["tickCount"] = json!(10);
        spec["spec"]["encoding"]["x"] = nominal("h");
        spec["spec"]["mark"] = json!("bar");
        spec["spec"]["height"] = json!(200);
        texts(&scene(&spec))
            .into_iter()
            .filter_map(|(text, ..)| text.parse::<f64>().ok())
            .fold(0.0, f64::max)
    };
    let sum = json!([{"op": "sum", "field": "v", "as": "sum"}]);
    // 50 in both parts, 100 in all. The bars stack the two records of a part.
    assert_eq!(sums(json!([{"joinaggregate": sum, "groupby": []}])), 100.0);
    assert_eq!(sums(json!([{"aggregate": sum}])), 50.0);
}

#[test]
fn shared_scales_follow_the_whole_data() {
    let mut spec = facets(json!({"column": with(nominal("h"), json!({"sort": "descending"}))}));
    spec["spec"]["encoding"]["color"] = nominal("g");
    let entries: Vec<String> = texts(&scene(&spec))
        .into_iter()
        .map(|(text, ..)| text)
        .filter(|text| matches!(text.as_str(), "a" | "b" | "c"))
        .collect();
    assert_eq!(entries, ["a", "b", "c"]);
}

/// The series of each view.
fn series(spec: &Value) -> Vec<Vec<fulgur_chart::ir::Series>> {
    let leaf = |node: &Node| match node {
        Node::Unit(leaf) => leaf.spec.series.clone(),
        _ => panic!("a unit is expected"),
    };
    grid(spec).children.iter().map(leaf).collect()
}

#[test]
fn bars_side_by_side_leave_room_for_groups_of_other_parts() {
    let mut spec = facets(json!({"column": nominal("h")}));
    spec["spec"] = json!({"mark": "bar", "encoding": {
        "x": nominal("h"), "y": {"field": "v", "type": "quantitative"},
        "xOffset": nominal("g"), "color": nominal("g"),
    }});
    // `x` has no `c`, `y` no `a`.
    for part in series(&spec) {
        let names: Vec<&str> = part.iter().map(|series| series.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c"]);
    }
    let widths: Vec<f64> = grid(&spec)
        .children
        .iter()
        .map(|node| match node {
            Node::Unit(leaf) => leaf.spec.width,
            _ => panic!("a unit is expected"),
        })
        .collect();
    assert_eq!(widths[0], widths[1]);
}

#[test]
fn stacked_areas_drop_to_zero_where_only_other_parts_have_records() {
    for x in [
        json!({"field": "m", "type": "ordinal"}),
        json!({"field": "d", "type": "temporal"}),
    ] {
        let row = |part: &str, month: u32, value: u32| json!({"p": part, "m": month, "d": format!("2026-0{month}-01"), "c": "s", "v": value});
        let spec = json!({
            "data": {"values": [row("a", 1, 5), row("a", 4, 7), row("b", 2, 3)]},
            "mark": "area",
            "encoding": {
                "x": x, "y": {"field": "v", "type": "quantitative"},
                "color": nominal("c"), "column": nominal("p"),
            },
        });
        let parts = series(&spec);
        assert_eq!(parts[0][0].values, [5.0, 0.0, 7.0]);
        assert_eq!(parts[1][0].values, [0.0, 3.0, 0.0]);
    }
}

#[test]
fn stacked_areas_stay_within_the_limits_with_the_months_of_all_parts() {
    // Two parts of 4 months and 3 colors: 12 values each by themselves, 24 over all months.
    let rows: Vec<Value> = (0..24)
        .map(|i| json!({"p": i / 12, "m": i / 3, "c": i % 3, "v": 1}))
        .collect();
    let spec = json!({
        "data": {"values": rows},
        "mark": "area",
        "encoding": {
            "x": {"field": "m", "type": "ordinal"}, "y": {"field": "v", "type": "quantitative"},
            "color": nominal("c"), "column": nominal("p"),
        },
    });
    let parse = |max_categorical_primitives| {
        let limits = InputLimits {
            max_categorical_primitives,
            ..InputLimits::default()
        };
        vegalite::parse_value_with_limits(spec.clone(), true, &limits)
    };
    let error = parse(20).unwrap_err();
    assert!(
        error.contains("stacked area series × categories product 24"),
        "{error}"
    );
    assert!(parse(1_000).is_ok());
}

#[test]
fn the_schema_takes_facets_and_gives_them_back() {
    let round_trip = |spec: &Value| {
        let spec: fulgur_chart::schema::VegaLiteSpec =
            serde_json::from_value(spec.clone()).unwrap();
        serde_json::to_value(spec).unwrap()
    };
    let mut view = view();
    view["mark"] = json!({"type": "point", "shape": "triangle-up"});
    view["encoding"]["angle"] = json!({"field": "v", "type": "quantitative"});
    let mut unit = view.clone();
    unit["data"] = data();
    for column in [
        json!({"field": "g", "header": null}),
        json!({"field": "g", "title": null}),
        json!({"field": "g", "header": {"title": null}}),
        json!({"field": "g"}),
    ] {
        unit["encoding"]["column"] = column.clone();
        assert_eq!(round_trip(&unit)["encoding"]["column"], column);
        let operator = json!({"data": data(), "facet": {"column": column}, "spec": view});
        let given = round_trip(&operator);
        assert_eq!(given["facet"]["column"], column);
        assert!(given["spec"]["encoding"]["angle"].is_object());
    }
}

/// Areas over months in the parts `a` (1 and 4) and `b` (2), and whether they are zero in the
/// months of the other part.
fn fills_months_of_other_parts(spec: Value) -> bool {
    let row =
        |part: &str, month: u32, value: u32| json!({"p": part, "m": month, "c": "s", "v": value});
    let mut spec = spec;
    spec["data"] = json!({"values": [row("a", 1, 5), row("a", 4, 7), row("b", 2, 3)]});
    let area = |node: &Node| match node {
        Node::Unit(leaf) => leaf.spec.series[0].values.clone(),
        Node::Layer(layer) => match &layer.children[0] {
            Node::Unit(leaf) => leaf.spec.series[0].values.clone(),
            _ => panic!("a unit is expected"),
        },
        _ => panic!("a view is expected"),
    };
    let parts: Vec<Vec<f64>> = grid(&spec).children.iter().map(area).collect();
    parts[0].len() == 3
}

#[test]
fn only_areas_stacked_before_the_division_fill_months_of_other_parts() {
    let area = |mark: Value, x: Value, color: Option<Value>| {
        let mut encoding = json!({
            "x": with(json!({"field": "m", "type": "ordinal"}), x),
            "y": {"field": "v", "type": "quantitative"},
        });
        if let Some(color) = color {
            encoding["color"] = with(nominal("c"), color);
        }
        json!({"mark": mark, "encoding": encoding})
    };
    let plain = || area(json!("area"), json!({}), Some(json!({})));
    let unit = |view: Value| {
        let mut view = view;
        view["encoding"]["column"] = nominal("p");
        fills_months_of_other_parts(view)
    };
    let colored = Some(json!({}));
    assert!(unit(plain()));
    assert!(unit(area(json!("area"), json!({}), None)));
    assert!(unit(area(
        json!("area"),
        json!({"sort": "ascending"}),
        colored.clone()
    )));
    for (mark, x, color) in [
        (json!({"type": "area", "line": true}), json!({}), json!({})),
        (json!({"type": "area", "point": true}), json!({}), json!({})),
        (json!("area"), json!({"sort": "descending"}), json!({})),
        (json!("area"), json!({"sort": [4, 2, 1]}), json!({})),
        (json!("area"), json!({}), json!({"sort": "descending"})),
    ] {
        let view = area(mark, x, Some(color));
        assert!(!unit(view.clone()), "{view}");
    }
    // An aggregate with nothing to stack has no gaps to fill.
    for (color, fills) in [(None, false), (colored.clone(), true)] {
        let mut summed = area(json!("area"), json!({}), color);
        summed["encoding"]["y"]["aggregate"] = json!("sum");
        assert_eq!(unit(summed), fills);
    }
    let mut unstacked = plain();
    unstacked["encoding"]["y"]["stack"] = Value::Null;
    assert!(!unit(unstacked));

    let layered = |layers: Value| {
        fills_months_of_other_parts(
            json!({"facet": {"column": nominal("p")}, "spec": {"layer": layers}}),
        )
    };
    assert!(layered(json!([plain()])));
    let line = with(
        plain(),
        json!({"mark": "tick", "data": {"values": [{"m": 1, "v": 2}]},
        "encoding": {"x": {"field": "m", "type": "ordinal"}}}),
    );
    assert!(layered(json!([plain(), line])), "its data is not divided");
    let points = with(plain(), json!({"mark": "point"}));
    assert!(!layered(json!([plain(), points])));
}

#[test]
fn a_layer_reads_the_other_groups_of_its_part_only() {
    let q = |field: &str| json!({"field": field, "type": "quantitative"});
    let rows: Vec<Value> = (0..20)
        .map(|v| json!({"p": if v < 10 { "a" } else { "b" }, "v": v}))
        .collect();
    let spec = json!({
        "data": {"values": rows},
        "facet": {"column": nominal("p")},
        "spec": {"layer": [
            {"transform": [{"density": "v"}], "mark": "point",
                "encoding": {"x": q("value"), "y": q("density")}},
            {"mark": "tick", "encoding": {"x": q("v")}},
        ]},
    });
    let extents: Vec<(f64, f64)> = grid(&spec)
        .children
        .iter()
        .map(|node| match node {
            Node::Layer(layer) => match &layer.children[0] {
                Node::Unit(leaf) => {
                    let points = &leaf.spec.series[0].points;
                    (points[0].x, points[points.len() - 1].x)
                }
                _ => panic!("a unit is expected"),
            },
            _ => panic!("a layer is expected"),
        })
        .collect();
    assert_eq!(extents, [(0.0, 9.0), (10.0, 19.0)]);
}

/// The fills of the bars of a drawing, from left to right.
fn bar_colors(spec: &Value) -> Vec<(u8, u8, u8)> {
    fn walk(items: &[Prim], dx: f64, out: &mut Vec<(f64, (u8, u8, u8))>) {
        for item in items {
            match item {
                Prim::Rect { x, fill, .. } if (fill.r, fill.g, fill.b) != (255, 255, 255) => {
                    out.push((x + dx, (fill.r, fill.g, fill.b)));
                }
                Prim::Group {
                    translate_x,
                    children,
                    ..
                } => walk(children, dx + translate_x, out),
                Prim::StrokeStyle { children, .. } => walk(children, dx, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&scene(spec).items, 0.0, &mut out);
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, color)| color).collect()
}

#[test]
fn conditional_colors_stay_on_their_bars_in_a_shared_domain() {
    const RED: (u8, u8, u8) = (255, 0, 0);
    const BLUE: (u8, u8, u8) = (0, 0, 255);
    let row = |part: &str, name: &str, v: u32| json!({"p": part, "n": name, "v": v});
    // `a` has no B, `b` has no A.
    let rows = [
        row("a", "A", 1),
        row("a", "C", 9),
        row("b", "B", 9),
        row("b", "C", 1),
    ];
    let bars = json!({"mark": "bar", "encoding": {
        "x": nominal("n"), "y": {"field": "v", "type": "quantitative"},
        "color": {"condition": {"test": "datum.v > 5", "value": "red"}, "value": "blue"},
    }});
    let facet = json!({"data": {"values": rows}, "facet": {"column": nominal("p")}, "spec": bars});
    assert_eq!(bar_colors(&facet), [BLUE, RED, RED, BLUE]);

    let views: Vec<Value> = rows
        .chunks(2)
        .map(|rows| with(bars.clone(), json!({"data": {"values": rows}})))
        .collect();
    let concat = json!({"hconcat": views, "resolve": {"scale": {"x": "shared"}}});
    assert_eq!(bar_colors(&concat), [BLUE, RED, RED, BLUE]);
}

#[test]
fn an_independent_color_scale_has_the_groups_of_its_part() {
    let mut spec = facets(json!({"column": nominal("h")}));
    spec["spec"] = json!({"mark": "bar", "encoding": {
        "x": nominal("h"), "y": {"field": "v", "type": "quantitative"},
        "xOffset": nominal("g"), "color": nominal("g"),
    }});
    // `x` has `a` and `b`, `y` has `b` and `c`; shared, the legend has all three once.
    let labels = |spec: &Value| {
        let mut labels: Vec<String> = texts(&scene(spec))
            .into_iter()
            .map(|(text, ..)| text)
            .filter(|text| ["a", "b", "c"].contains(&text.as_str()))
            .collect();
        labels.sort();
        labels
    };
    assert_eq!(labels(&spec), ["a", "b", "c"]);
    spec["resolve"] = json!({"scale": {"color": "independent"}});
    assert_eq!(labels(&spec), ["a", "b", "b", "c"]);
    // Each scale starts with the first color.
    let colors = bar_colors(&spec);
    assert_eq!(colors[0], colors[2]);
    assert_eq!(colors[1], colors[3]);
}

// --- The drawing ---------------------------------------------------------------------------

fn assert_texts(spec: &Value, size: (f64, f64), expected: &[(&str, f64, f64)]) {
    let scene = scene(spec);
    let near = |a: f64, b: f64| (a - b).abs() <= 1.05;
    assert!(
        near(scene.width, size.0) && near(scene.height, size.1),
        "{}x{}",
        scene.width,
        scene.height
    );
    let texts = texts(&scene);
    for (text, x, y) in expected {
        assert!(
            texts
                .iter()
                .any(|(found, a, b)| found == text && near(*a, *x) && near(*b, *y)),
            "{text} at {x}, {y}: {texts:?}"
        );
    }
}

fn count(spec: &Value, text: &str) -> usize {
    let texts = texts(&scene(spec));
    texts.iter().filter(|(found, ..)| found == text).count()
}

#[test]
fn headers_stand_around_the_grid() {
    let rows_and_columns = facets(json!({"row": nominal("g"), "column": nominal("h")}));
    assert_texts(
        &rows_and_columns,
        (237.0, 257.0),
        &[
            ("g", 14.0, 146.0),
            ("h", 153.0, 14.0),
            ("a", 44.9, 77.0),
            ("b", 44.9, 145.5),
            ("c", 44.9, 214.0),
            ("x", 106.0, 44.0),
            ("y", 194.2, 44.0),
            // The shared axes, beside the empty cells too.
            ("20", 68.5, 197.5),
            ("40", 224.7, 250.5),
        ],
    );
    assert_eq!(count(&rows_and_columns, "40"), 2);
    let wrapped = with(facets(nominal("g")), json!({"columns": 2}));
    assert_texts(
        &wrapped,
        (180.0, 198.0),
        &[
            ("g", 99.0, 14.0),
            ("a", 55.0, 42.0),
            ("b", 143.2, 35.3),
            ("c", 55.0, 123.5),
            ("40", 85.5, 191.5),
            // Under the empty place as well.
            ("40", 173.7, 191.5),
        ],
    );
}

#[test]
fn headers_take_other_sides() {
    let orient =
        |field: &str, orient: &str| with(nominal(field), json!({"header": {"orient": orient}}));
    assert_texts(
        &facets(json!({"row": orient("g", "right"), "column": orient("h", "bottom")})),
        (237.0, 261.0),
        &[
            ("g", 223.0, 99.0),
            ("h", 102.0, 254.0),
            ("a", 193.0, 30.0),
            ("x", 55.0, 223.0),
            ("y", 143.2, 223.0),
            ("40", 173.7, 203.5),
        ],
    );
    let header = json!({"labelAngle": 0, "labelAlign": "left", "titleOrient": "right"});
    let spec = facets(json!({"row": with(nominal("g"), json!({"header": header}))}));
    assert_texts(
        &spec,
        (144.0, 210.0),
        &[("g", 130.0, 99.0), ("b", 5.3, 101.5), ("40", 100.5, 203.5)],
    );
}

#[test]
fn names_beside_single_views_cannot_be_removed() {
    // As in Vega-Lite, which removes those beside the grid only.
    for header in [json!(null), json!({"labels": false})] {
        let header = json!({"header": header});
        let wrapped = facets(with(nominal("g"), header.clone()));
        assert_eq!(count(&wrapped, "a"), 1, "{header}");
        let rows = facets(json!({"row": with(nominal("g"), header.clone())}));
        assert_eq!(count(&rows, "a"), 0, "{header}");
    }
}

#[test]
fn headers_have_options() {
    let header = json!({"title": null, "labelPadding": 2, "labelAnchor": "start"});
    let spec = |members: Value| {
        let facet = json!({"column": with(nominal("g"), members)});
        with(facets(facet), json!({"spacing": 5}))
    };
    let expected: &[(&str, f64, f64)] = &[("a", 25.0, 13.0), ("b", 98.2, 13.0), ("c", 171.5, 13.0)];
    let own = spec(json!({"header": header}));
    assert_texts(&own, (244.0, 88.0), expected);
    assert_eq!(count(&own, "g"), 0);
    let config = with(
        spec(json!({})),
        json!({"config": {
            "header": {"title": null, "labelPadding": 30},
            "headerColumn": {"labelPadding": 2, "labelAnchor": "start"},
            "headerRow": {"labelPadding": 50},
        }}),
    );
    assert_eq!(scene(&config), scene(&own));
    assert_eq!(count(&spec(json!({"header": null})), "a"), 0);
    let without = spec(json!({"header": {"labels": false}}));
    assert_eq!((count(&without, "a"), count(&without, "g")), (0, 1));
    assert_eq!(count(&spec(json!({"title": "Group"})), "Group"), 1);
}

#[test]
fn independent_axes_stand_beside_every_view() {
    let mut spec = facets(json!({"row": nominal("g"), "column": nominal("h")}));
    spec["resolve"] = json!({"axis": {"x": "independent", "y": "independent"}});
    assert_texts(
        &spec,
        (254.0, 296.0),
        &[
            ("g", 14.0, 174.0),
            ("a", 44.0, 82.0),
            ("y", 211.2, 44.0),
            ("40", 241.7, 203.0),
            ("40", 241.7, 288.5),
        ],
    );
    // Four views have data, the others have no axis.
    assert_eq!(count(&spec, "40"), 4);
}

#[test]
fn axes_without_a_grid_take_no_room_between_the_views() {
    let height = |axis: Value| {
        let mut spec = facets(json!({"row": nominal("g")}));
        spec["spec"]["encoding"]["x"] = with(nominal("h"), json!({"axis": axis}));
        scene(&spec).height
    };
    assert_eq!(height(json!({"offset": 20})) - height(json!({})), 20.0);
    let grid = |offset: u32| height(json!({"grid": true, "offset": offset}));
    // The grid of three views and the axis below them.
    assert_eq!(grid(20) - grid(0), 80.0);
}

#[test]
fn the_facet_example_leaves_one_cell_empty() {
    let example = include_str!("../../../examples/specs/vegalite-facet.json");
    let grid = grid(&serde_json::from_str(example).unwrap());
    let empty = |cells: &[Option<usize>]| cells.iter().filter(|cell| cell.is_none()).count();
    assert_eq!(
        (grid.children.len(), empty(&grid.facet.unwrap().cells)),
        (5, 1)
    );
}

// --- Errors --------------------------------------------------------------------------------

#[test]
fn wrong_facets_are_errors() {
    let channel = |definition: Value| {
        let mut unit = view();
        unit["data"] = data();
        unit["encoding"]["row"] = definition;
        unit
    };
    let spec = |member: &str, value: Value| {
        let mut spec = facets(nominal("g"));
        spec["spec"][member] = value;
        spec
    };
    for (spec, expected) in [
        (facets(json!("g")), "facet must be an object"),
        (facets(json!({})), "facet.field must be the name"),
        (
            facets(json!({"row": {}})),
            "facet.row.field must be the name",
        ),
        (
            channel(json!({"value": 1})),
            "encoding.row.field must be the name",
        ),
        (
            channel(with(nominal("g"), json!({"sort": "up"}))),
            "encoding.row.sort must be",
        ),
        (
            facets(with(nominal("g"), json!({"header": 1}))),
            "facet.header must be an object or null",
        ),
        (
            facets(with(
                nominal("g"),
                json!({"header": {"labelExpr": "datum."}}),
            )),
            "facet.header.labelExpr",
        ),
        (json!({"facet": nominal("g")}), "spec must be the view"),
        (spec("data", data()), "spec.data is not supported"),
        (
            with(facets(nominal("g")), json!({"encoding": {}})),
            "facet cannot be combined with encoding",
        ),
        (
            facets(nominal("missing")),
            "facet.field missing is not in the data",
        ),
        (facets(nominal("o.k")), "facet.field o.k is not in the data"),
        (
            facets(with(
                json!({"field": "v", "timeUnit": "month"}),
                json!({"sort": [{"month": 1}]}),
            )),
            "facet.sort[0] must be a value of the field as its label shows it",
        ),
        (
            facets(with(
                nominal("g"),
                json!({"header": {"title": {"text": "x"}}}),
            )),
            "the title of a facet must be a string",
        ),
        (
            facets(json!({"row": nominal("missing"), "column": 1})),
            "facet.column must be an object",
        ),
        (
            json!({"facet": nominal("g"), "data": {"values": []}, "spec": view()}),
            "the facet has no data",
        ),
        (
            json!({"facet": nominal("g"), "data": data(), "spec": facets(nominal("h"))}),
            "spec must be a unit view or a layer",
        ),
    ] {
        let error = error(spec);
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn errors_in_the_views_name_the_spec() {
    let mut spec = facets(nominal("g"));
    spec["spec"]["encoding"]["x"]["type"] = json!("ratio");
    let error = error(spec);
    assert!(error.contains("spec"), "{error}");
    assert!(!error.contains("concat"), "{error}");
}

#[test]
fn unknown_members_are_errors_in_strict_mode() {
    let strict = |spec: Value| {
        vegalite::parse_value(spec.clone(), false).expect("the default mode ignores it");
        vegalite::parse_value(spec, true).unwrap_err()
    };
    for (spec, expected) in [
        (
            facets(with(nominal("g"), json!({"stack": 1}))),
            "unknown key: facet.stack",
        ),
        (
            facets(json!({"row": nominal("g"), "depth": 1})),
            "unknown key: facet.depth",
        ),
        (
            facets(with(nominal("g"), json!({"header": {"labelTilt": 1}}))),
            "unknown key: facet.header.labelTilt",
        ),
        (
            with(
                facets(nominal("g")),
                json!({"config": {"headerRow": {"tilt": 1}}}),
            ),
            "unknown key: config.headerRow.tilt",
        ),
        (
            with(facets(nominal("g")), json!({"width": 100})),
            "unknown key: width",
        ),
        (
            with(
                facets(nominal("g")),
                json!({"config": {"facet": {"title": null}}}),
            ),
            "unknown key: config.facet.title",
        ),
        (
            {
                let mut unit = with(view(), json!({"data": data(), "columns": 2}));
                unit["encoding"]["column"] = nominal("g");
                unit
            },
            "unknown key: columns",
        ),
    ] {
        assert_eq!(strict(spec), expected);
    }
}

#[test]
fn values_of_other_types_are_errors_in_strict_mode() {
    for definition in [
        json!({"header": {"format": 7}}),
        json!({"header": {"labelExpr": 7}}),
        json!({"header": {"labelLineHeight": "x"}}),
        json!({"header": {"title": ["one", 2]}}),
        json!({"title": ["one", 2]}),
        json!({"type": "bogus"}),
        json!({"sort": {"field": "v", "by": 1}}),
    ] {
        let spec = facets(with(nominal("g"), definition));
        let error = vegalite::parse_value(spec, true).unwrap_err();
        assert!(error.starts_with("facet"), "{error}");
    }
    for layout in [
        json!({"spacing": false}),
        json!({"center": 0}),
        json!({"align": 0}),
        json!({"columns": 2}),
    ] {
        let mut unit = view();
        unit["data"] = data();
        unit["encoding"]["column"] = with(nominal("g"), layout);
        let error = vegalite::parse_value(unit, true).unwrap_err();
        assert!(error.contains("encoding.column"), "{error}");
    }
}

#[test]
fn listed_values_match_their_own_type_only() {
    let number = |sort: Value| columns(json!({"field": "v", "type": "ordinal", "sort": sort}));
    assert_eq!(number(json!(["20", 30])), ["30", "10", "20", "40"]);
}

#[test]
fn facets_stay_within_the_view_and_copy_limits() {
    let rows = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|v| json!({"g": v, "h": v, "v": v, "w": v}))
            .collect()
    };
    let mut spec = facets(json!({"row": nominal("g"), "column": nominal("h")}));
    spec["data"]["values"] = json!(rows(17));
    assert!(error(spec.clone()).contains("the facet has 289 views"));
    spec["data"]["values"] = json!(rows(3));
    let limits = InputLimits {
        max_vega_composition_views: 8,
        ..InputLimits::default()
    };
    assert!(vegalite::parse_value_with_limits(spec, true, &limits).is_err());

    // The views of all facets count, before their data is copied.
    let values: Vec<Value> = (0..1_000)
        .map(|v| json!({"g": (v % 3).to_string(), "v": v, "w": v}))
        .collect();
    let mut one = facets(json!({"column": nominal("g")}));
    one.as_object_mut().unwrap().remove("data");
    let many = json!({"data": {"values": values}, "concat": vec![one.clone(); 1_000]});
    assert!(
        vegalite::parse_value(many, false)
            .unwrap_err()
            .contains("beside the 255 of other facets")
    );

    // Every facet keeps the whole data beside its parts.
    let wide: Vec<Value> = (0..3_000)
        .map(|v| json!({"g": "x", "v": v, "w": v}))
        .collect();
    let many = json!({"data": {"values": wide}, "concat": vec![one; 200]});
    let error_of = |spec| vegalite::parse_value(spec, false).unwrap_err();
    assert!(error_of(many).contains("the facets hold more than 1000000 values of data"));

    // The data of a layer is copied for each view.
    let mut own = view();
    own["data"] = json!({"values": rows(5_000)});
    let copied = json!({"data": {"values": rows(200)}, "facet": nominal("g"),
        "spec": {"layer": [view(), own]}});
    assert!(error(copied).contains("the views of the facet hold more than"));
}
