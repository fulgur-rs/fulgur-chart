//! Sizes, colors, opacities and angles that Vega-Lite takes from the data or from the tests
//! of a `condition`. The expected numbers are those of vega-lite 6.5.0.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, Color};
use fulgur_chart::layout;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn rows() -> Value {
    json!([
        {"x": 0, "y": 0, "a": 5, "b": 0.5, "c": "A"},
        {"x": 1, "y": 2, "a": 15, "b": 1.5, "c": "B"},
        {"x": 2, "y": 4, "a": 25, "b": 2.5, "c": "A"}
    ])
}

fn unit(mark: Value, encoding: Value) -> Value {
    let mut spec = json!({
        "data": {"values": rows()},
        "mark": mark,
        "encoding": {
            "x": {"field": "x", "type": "quantitative"},
            "y": {"field": "y", "type": "quantitative"}
        }
    });
    for (channel, definition) in encoding.as_object().unwrap() {
        spec["encoding"][channel] = definition.clone();
    }
    spec
}

/// Parse in strict mode, which the typed schema must agree with.
fn parse(spec: Value) -> ChartSpec {
    if let Err(error) = serde_json::from_value::<VegaLiteSpec>(spec.clone()) {
        panic!("typed schema: {error}: {spec}");
    }
    vegalite::parse_value(spec.clone(), true).unwrap_or_else(|error| panic!("{error}: {spec}"))
}

fn svg(spec: &ChartSpec) -> String {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    render_svg(
        &layout::build_scene_checked(spec, &measurer).unwrap(),
        "sans-serif",
    )
}

fn error(spec: Value) -> String {
    vegalite::parse_value(spec.clone(), false).expect_err(&spec.to_string())
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-3, "{actual} != {expected}");
}

fn all_close(actual: impl IntoIterator<Item = f64>, expected: &[f64]) {
    let actual: Vec<f64> = actual.into_iter().collect();
    assert_eq!(actual.len(), expected.len(), "{actual:?}");
    for (actual, expected) in actual.into_iter().zip(expected) {
        close(actual, *expected);
    }
}

/// The areas of the points.
fn areas(spec: &ChartSpec) -> Vec<f64> {
    spec.series
        .iter()
        .flat_map(|series| &series.points)
        .map(|point| (2.0 * point.r.unwrap()).powi(2))
        .collect()
}

fn strokes(spec: &ChartSpec) -> Vec<Color> {
    let series = &spec.series[0];
    (0..series.points.len())
        .map(|index| series.marker_stroke_at(index))
        .collect()
}

fn fills(spec: &ChartSpec) -> Vec<Color> {
    let series = &spec.series[0];
    let count = series.points.len().max(series.values.len());
    (0..count)
        .map(|index| series.marker_fill_at(index))
        .collect()
}

fn rgb(color: Color) -> (u8, u8, u8) {
    (color.r, color.g, color.b)
}

const BLUE: (u8, u8, u8) = (76, 120, 168);

#[test]
fn sizes_come_from_a_field_on_every_symbol() {
    for mark in ["point", "circle", "square"] {
        let spec = parse(unit(
            json!(mark),
            json!({"size": {"field": "a", "type": "quantitative"}}),
        ));
        // 4 to 361 over 0 to 25.
        all_close(areas(&spec), &[75.4, 218.2, 361.0]);
    }
}

#[test]
fn a_size_scale_takes_its_options() {
    let size = |scale: Value| {
        areas(&parse(unit(
            json!("circle"),
            json!({"size": {"field": "a", "type": "quantitative", "scale": scale}}),
        )))
    };
    all_close(
        size(json!({"rangeMax": 1000, "zero": false})),
        &[4.0, 502.0, 1000.0],
    );
    all_close(
        size(json!({"domain": [0, 100], "range": [0, 1000]})),
        &[50.0, 150.0, 250.0],
    );
    all_close(
        size(json!({"domain": [10, 20], "range": [0, 100], "clamp": true})),
        &[0.0, 50.0, 100.0],
    );
    all_close(
        size(json!({"domain": [10, 20], "range": [100, 200]})),
        &[50.0, 150.0, 250.0],
    );
    all_close(
        size(json!({"type": "sqrt", "range": [0, 100]})),
        &[44.7214, 77.4597, 100.0],
    );
    all_close(
        size(json!({"type": "pow", "exponent": 2, "range": [0, 100]})),
        &[4.0, 36.0, 100.0],
    );
    all_close(
        size(json!({"range": [0, 100], "reverse": true})),
        &[80.0, 40.0, 0.0],
    );
    // A scale of pieces.
    all_close(
        size(json!({"domain": [0, 10, 30], "range": [0, 100, 200]})),
        &[50.0, 125.0, 175.0],
    );
    all_close(size(Value::Null), &[5.0, 15.0, 25.0]);
}

#[test]
fn broken_scales_are_named() {
    for (scale, message) in [
        (json!({"type": "log"}), "encoding.size.scale.type must be"),
        (
            json!({"domain": [1, "b"]}),
            "encoding.size.scale.domain must be",
        ),
        (
            json!({"domain": [1, 3, 2]}),
            "encoding.size.scale.domain must be sorted",
        ),
        (json!({"range": [1, 1e300]}), "too large"),
        (json!({"exponent": 0}), "encoding.size.scale.exponent"),
        (
            json!({"nice": true}),
            "encoding.size.scale.nice is not supported",
        ),
        (
            json!({"scheme": "blues"}),
            "encoding.size.scale.scheme is not supported",
        ),
        (json!([1]), "encoding.size.scale must be an object"),
    ] {
        let error = error(unit(
            json!("point"),
            json!({"size": {"field": "a", "type": "quantitative", "scale": scale}}),
        ));
        assert!(error.contains(message), "{error}");
    }
    for (definition, message) in [
        (
            json!({"field": "c", "type": "nominal"}),
            "must be \"quantitative\"",
        ),
        (json!({"field": "c"}), "must contain numbers"),
        (
            json!({"field": "a", "value": 1}),
            "both a field and a value",
        ),
        (
            json!({"value": "big"}),
            "encoding.size.value must be a number",
        ),
        (json!({}), "encoding.size.field is required"),
        (json!(3), "encoding.size must be an object"),
    ] {
        let error = error(unit(json!("point"), json!({"size": definition})));
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn constant_sizes_come_from_the_mark_or_the_channel() {
    let mark = json!({"type": "circle", "size": 200});
    all_close(areas(&parse(unit(mark.clone(), json!({})))), &[200.0; 3]);
    let spec = parse(unit(mark.clone(), json!({"size": {"value": 50}})));
    all_close(areas(&spec), &[50.0; 3]);
    // Records that no test matches keep the size of the mark.
    let condition = json!({"size": {"condition": {"test": "datum.a > 10", "value": 90}}});
    let spec = parse(unit(mark, condition.clone()));
    all_close(areas(&spec), &[200.0, 90.0, 90.0]);
    let spec = parse(unit(json!("circle"), condition));
    all_close(areas(&spec), &[30.0, 90.0, 90.0]);
}

#[test]
fn opacities_widths_and_angles_come_from_fields() {
    let spec = parse(unit(
        json!("point"),
        json!({
            "opacity": {"field": "b", "type": "quantitative"},
            "strokeWidth": {"field": "a", "type": "quantitative"},
            "angle": {"field": "a", "type": "quantitative", "scale": {"domain": [0, 360]}}
        }),
    ));
    all_close(
        strokes(&spec).iter().map(|color| f64::from(color.a)),
        &[0.3, 0.55, 0.8],
    );
    let series = &spec.series[0];
    all_close(
        (0..3).map(|index| series.marker_border_width_at(index)),
        &[1.0, 2.5, 4.0],
    );
    all_close(
        (0..3).map(|index| series.marker_rotation_at(index)),
        &[5.0, 15.0, 25.0],
    );
    // The parts multiply.
    let spec = parse(unit(
        json!({"type": "circle", "opacity": 0.5}),
        json!({"fillOpacity": {"field": "b", "type": "quantitative", "scale": {"range": [0, 1]}}}),
    ));
    all_close(
        fills(&spec).iter().map(|color| f64::from(color.a)),
        &[0.0, 0.25, 0.5],
    );
}

#[test]
fn the_first_test_that_holds_colors_a_record() {
    let color = json!({"color": {
        "condition": [
            {"test": "datum.a > 20", "value": "red"},
            {"test": {"field": "a", "gt": 10}, "value": "lime"}
        ],
        "value": "black"
    }});
    for mark in ["circle", "square"] {
        let spec = parse(unit(json!(mark), color.clone()));
        let colors: Vec<_> = fills(&spec).into_iter().map(rgb).collect();
        assert_eq!(colors, [(0, 0, 0), (0, 255, 0), (255, 0, 0)]);
    }
    let spec = parse(unit(json!("point"), color.clone()));
    let colors: Vec<_> = strokes(&spec).into_iter().map(rgb).collect();
    assert_eq!(colors, [(0, 0, 0), (0, 255, 0), (255, 0, 0)]);
    assert!(fills(&spec).iter().all(|color| color.a == 0.0));

    let mut bars = unit(json!("bar"), color);
    bars["encoding"]["x"] = json!({"field": "x", "type": "ordinal"});
    let colors: Vec<_> = fills(&parse(bars)).into_iter().map(rgb).collect();
    assert_eq!(colors, [(0, 0, 0), (0, 255, 0), (255, 0, 0)]);
}

#[test]
fn a_condition_overrides_a_color_field() {
    let spec = parse(unit(
        json!("circle"),
        json!({"color": {
            "field": "c", "type": "nominal",
            "condition": {"test": "datum.a > 20", "value": "red"}
        }}),
    ));
    assert_eq!(spec.series.len(), 2);
    let colors: Vec<_> = fills(&spec).into_iter().map(rgb).collect();
    assert_eq!(colors, [BLUE, (255, 0, 0)]);
    assert_eq!(rgb(spec.series[1].marker_fill_at(0)), (245, 133, 24));
}

#[test]
fn a_conditional_field_becomes_the_channel() {
    let spec = parse(unit(
        json!("circle"),
        json!({"color": {
            "condition": {"test": "datum.a < 20", "field": "c", "type": "nominal"},
            "value": "grey"
        }}),
    ));
    let colors: Vec<_> = fills(&spec).into_iter().map(rgb).collect();
    assert_eq!(colors, [BLUE, (128, 128, 128)]);
}

#[test]
fn stacked_bars_keep_the_looks_of_their_records() {
    let spec = parse(json!({
        "data": {"values": [
            {"k": "p", "s": "a", "v": 1}, {"k": "p", "s": "b", "v": 2},
            {"k": "q", "s": "a", "v": 3}, {"k": "q", "s": "b", "v": 4}
        ]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"},
            "color": {"field": "s", "type": "nominal"},
            "opacity": {"condition": {"test": "datum.v == 3", "value": 1}, "value": 0.5}
        }
    }));
    for series in &spec.series {
        assert_eq!(series.color_index_offset, 0);
        for (index, value) in series.values.iter().enumerate() {
            let expected = if *value == 3.0 { 1.0 } else { 0.5 };
            close(f64::from(series.fill_at(index).a), expected);
        }
    }
}

#[test]
fn records_of_one_bar_must_agree() {
    let error = error(json!({
        "data": {"values": [{"k": "p", "v": 1}, {"k": "p", "v": 2}]},
        "mark": "bar",
        "encoding": {
            "x": {"field": "k", "type": "nominal"},
            "y": {"field": "v", "type": "quantitative"},
            "color": {"condition": {"test": "datum.v > 1", "value": "red"}, "value": "blue"}
        }
    }));
    assert!(error.contains("different looks"), "{error}");
}

#[test]
fn tests_recolor_heatmap_cells_and_texts() {
    let spec = parse(json!({
        "data": {"values": rows()},
        "mark": "rect",
        "encoding": {
            "x": {"field": "x", "type": "ordinal"},
            "y": {"field": "y", "type": "ordinal"},
            "color": {"field": "a", "type": "quantitative",
                "condition": {"test": "datum.a == 15", "value": "red"}}
        }
    }));
    let ChartKind::VegaRect { cells, .. } = &spec.kind else {
        panic!("expected a heatmap");
    };
    let red = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 1.0,
    };
    let reds = cells
        .iter()
        .flatten()
        .flatten()
        .filter(|cell| **cell == red);
    assert_eq!(reds.count(), 1);
    assert_eq!(cells[1][1], Some(red));

    let spec = parse(unit(
        json!("text"),
        json!({
            "text": {"field": "a"},
            "color": {"condition": {"test": "datum.a > 10", "value": "red"}, "value": "black"},
            "size": {"condition": {"test": "datum.a > 20", "value": 30}},
            "opacity": {"condition": {"test": "datum.a > 20", "value": 0.5}}
        }),
    ));
    let ChartKind::VegaText(data) = &spec.kind else {
        panic!("expected texts");
    };
    let colors: Vec<_> = data.marks.iter().map(|mark| rgb(mark.fill)).collect();
    assert_eq!(colors, [(0, 0, 0), (255, 0, 0), (255, 0, 0)]);
    all_close(
        data.marks.iter().map(|mark| f64::from(mark.fill.a)),
        &[1.0, 1.0, 0.5],
    );
}

#[test]
fn parameters_are_read_as_they_start() {
    let color = |params: Value| {
        let mut spec = unit(
            json!("circle"),
            json!({"color": {"condition": {"param": "p", "value": "red"}, "value": "black"}}),
        );
        spec["params"] = params;
        let spec = vegalite::parse_value(spec, false).unwrap();
        fills(&spec).into_iter().map(rgb).collect::<Vec<_>>()
    };
    let (red, black) = ((255, 0, 0), (0, 0, 0));
    // An empty selection holds for everything.
    assert_eq!(
        color(json!([{"name": "p", "select": "interval"}])),
        [red; 3]
    );
    assert_eq!(
        color(json!([{"name": "p", "select": "interval", "value": {"x": [0.5, 1.5]}}])),
        [black, red, black]
    );
    assert_eq!(color(json!([{"name": "p", "value": false}])), [black; 3]);
}

#[test]
fn fill_and_stroke_fields_are_color_fields() {
    let field = json!({"field": "c", "type": "nominal"});
    let render = |spec: Value| svg(&parse(spec));
    for (mark, side) in [("circle", "fill"), ("point", "stroke"), ("square", "fill")] {
        let by_side = render(unit(json!(mark), json!({side: field})));
        let by_color = render(unit(json!(mark), json!({"color": field})));
        assert_eq!(by_side, by_color, "{mark}");
    }
    // A fill on a hollow point keeps the default outline.
    let spec = parse(unit(json!("point"), json!({"fill": field})));
    assert_eq!(spec.series.len(), 2);
    assert_eq!(rgb(spec.series[1].marker_fill_at(0)), (245, 133, 24));
    assert_eq!(rgb(spec.series[1].marker_stroke_at(0)), BLUE);
    close(spec.series[1].marker_border_width_at(0), 2.0);
}

#[test]
fn binned_points_sit_in_the_middle_of_their_bins() {
    let spec = parse(unit(
        json!("circle"),
        json!({
            "x": {"field": "a", "type": "quantitative", "bin": {"step": 10}},
            "size": {"aggregate": "count"}
        }),
    ));
    let xs: Vec<f64> = spec.series[0].points.iter().map(|point| point.x).collect();
    all_close(xs, &[5.0, 15.0, 25.0]);
    assert_eq!((spec.x_axis.min, spec.x_axis.max), (Some(0.0), Some(30.0)));
    assert!(!spec.x_axis.grid.display);
    assert!(spec.y_axis.grid.display);
    // One record in each: all as large as the largest, (0.95 * 20)².
    all_close(areas(&spec), &[361.0; 3]);
    assert_eq!(
        spec.legend_options.vega_legends[0].title.as_deref(),
        Some("Count of Records")
    );

    // Bins of the data itself.
    let mut spec = unit(
        json!("point"),
        json!({
            "x": {"field": "s", "type": "quantitative", "bin": "binned"},
            "x2": {"field": "e"}
        }),
    );
    spec["data"]["values"] = json!([{"s": 0, "e": 4, "y": 1}, {"s": 4, "e": 10, "y": 2}]);
    let spec = parse(spec);
    let xs: Vec<f64> = spec.series[0].points.iter().map(|point| point.x).collect();
    all_close(xs, &[2.0, 7.0]);
    assert_eq!((spec.x_axis.min, spec.x_axis.max), (Some(0.0), Some(10.0)));
}

#[test]
fn views_of_a_composition_share_binned_axes_and_sizes() {
    let circle = json!({
        "mark": "circle",
        "encoding": {
            "x": {"field": "a", "type": "quantitative", "bin": {"step": 10}},
            "y": {"field": "y", "type": "quantitative"},
            "size": {"aggregate": "count"}
        }
    });
    let spec = parse(json!({"data": {"values": rows()}, "hconcat": [circle, circle]}));
    let svg = svg(&spec);
    assert_eq!(svg.matches("Count of Records").count(), 1);
    assert_eq!(svg.matches(">30<").count(), 2);
}

#[test]
fn channels_of_one_field_share_a_legend() {
    let legends = |encoding: Value| {
        parse(unit(json!("point"), encoding))
            .legend_options
            .vega_legends
    };
    let field = |name: &str| json!({"field": name, "type": "quantitative"});
    let shared = legends(json!({
        "size": field("a"), "strokeWidth": field("a"), "opacity": field("b"),
        "angle": field("a"), "color": {"field": "c", "type": "nominal"}
    }));
    let titles: Vec<_> = shared
        .iter()
        .map(|legend| legend.title.as_deref())
        .collect();
    assert_eq!(titles, [Some("c"), Some("a"), Some("b")]);
    let widths: Vec<f64> = shared[1]
        .entries
        .iter()
        .map(|entry| entry.symbol.stroke_width)
        .collect();
    assert!(
        widths.windows(2).all(|pair| pair[0] < pair[1]),
        "{widths:?}"
    );
    let alphas: Vec<f32> = shared[2]
        .entries
        .iter()
        .map(|entry| entry.symbol.stroke.unwrap().a)
        .collect();
    assert!(
        alphas.windows(2).all(|pair| pair[0] < pair[1]),
        "{alphas:?}"
    );

    let mut hidden = field("a");
    hidden["legend"] = Value::Null;
    assert!(legends(json!({"opacity": hidden})).is_empty());
}

#[test]
fn weekday_and_month_names_sort_time_units() {
    let labels = |unit: &str, sort: Value| {
        let spec = parse(json!({
            "data": {"values": [
                {"t": "2021-01-05", "v": 1}, {"t": "2021-02-01", "v": 2}, {"t": "2021-03-07", "v": 3}
            ]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "t", "timeUnit": unit, "type": "ordinal", "sort": sort},
                "y": {"field": "v", "type": "quantitative"}
            }
        }));
        spec.categories
    };
    assert_eq!(
        labels("day", json!(["mon", "Tuesday", "SUN"])),
        ["Mon", "Tue", "Sun"]
    );
    assert_eq!(
        labels("month", json!(["march", "Jan", "feb"])),
        ["Mar", "Jan", "Feb"]
    );
}
