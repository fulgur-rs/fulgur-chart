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
    // Without one, Vega's own default takes over.
    let spec = parse(unit(json!("circle"), condition));
    all_close(areas(&spec), &[64.0, 90.0, 90.0]);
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

/// Red for the records that pass `test`, blue for the others.
fn highlight(test: &str) -> Value {
    json!({"condition": {"test": test, "value": "red"}, "value": "blue"})
}

const RED: (u8, u8, u8) = (255, 0, 0);
const PLAIN: (u8, u8, u8) = (0, 0, 255);

#[test]
fn tests_see_missing_values_before_they_are_named() {
    let bars = |test: &str| {
        let spec = parse(json!({
            "data": {"values": [{"a": null, "v": 2}, {"a": "b", "v": 3}, {"v": 4}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "a", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative"},
                "color": highlight(test)
            }
        }));
        let of = |label: &str| {
            let index = spec.categories.iter().position(|name| name == label);
            rgb(spec.series[0].fill_at(index.unwrap()))
        };
        [of("null"), of("b"), of("undefined")]
    };
    assert_eq!(bars("datum.a === null"), [RED, PLAIN, PLAIN]);
    assert_eq!(bars("isValid(datum.a)"), [PLAIN, RED, PLAIN]);

    // Rows that are dropped take their results along.
    let spec = parse(json!({
        "data": {"values": [{"x": null, "y": 1, "k": 1}, {"x": 2, "y": 2, "k": 2}, {"x": 3, "y": 3, "k": 3}]},
        "mark": "circle",
        "encoding": {
            "x": {"field": "x", "type": "quantitative"},
            "y": {"field": "y", "type": "quantitative"},
            "color": highlight("datum.k == 3")
        }
    }));
    let colors: Vec<_> = fills(&spec).into_iter().map(rgb).collect();
    assert_eq!(colors, [PLAIN, RED]);
}

#[test]
fn tests_read_dates_behind_time_units_and_refuse_derived_names() {
    let spec = |test: &str| {
        json!({
            "data": {"values": [{"t": "2020-03-03", "v": 1}, {"t": "2020-04-03", "v": 2}]},
            "mark": "circle",
            "encoding": {
                "x": {"field": "t", "type": "temporal", "timeUnit": "month"},
                "y": {"field": "v", "type": "quantitative"},
                "color": highlight(test)
            }
        })
    };
    let colors: Vec<_> = fills(&parse(spec("datum.t < datetime(2020, 3, 1)")))
        .into_iter()
        .map(rgb)
        .collect();
    assert_eq!(colors, [RED, PLAIN]);
    assert!(error(spec("datum.month_t > 0")).contains("month_t"));
    // A field that only starts alike is an ordinary one.
    parse(spec("datum.month_total > 0"));

    let binned = |test: &str| {
        unit(
            json!("circle"),
            json!({
                "x": {"field": "a", "type": "quantitative", "bin": true},
                "color": highlight(test)
            }),
        )
    };
    assert!(error(binned("datum.bin_maxbins_10_a > 3")).contains("bin_maxbins_10_a"));
    parse(binned("datum.a > 3"));
}

#[test]
fn cells_with_several_records_need_one_look() {
    let spec = |color: Value| {
        json!({
            "data": {"values": [{"c": "x", "r": "a", "q": 1}, {"c": "x", "r": "a", "q": 10}]},
            "mark": "rect",
            "encoding": {
                "x": {"field": "c", "type": "nominal"},
                "y": {"field": "r", "type": "nominal"},
                "color": color
            }
        })
    };
    let condition = json!({"test": "datum.q < 3", "value": "red"});
    let color = json!({"field": "q", "type": "quantitative", "condition": condition});
    assert!(error(spec(color.clone())).contains("different looks"));
    // Aggregated records have one look; the test reads the aggregated record.
    let fill = |test: &str| {
        let mut aggregated = color.clone();
        aggregated["aggregate"] = json!("mean");
        aggregated["condition"]["test"] = json!(test);
        svg(&parse(spec(aggregated))).contains("#ff0000")
    };
    assert!(!fill("datum.q < 3"));
    assert!(fill("datum.mean_q < 6"));
}

#[test]
fn a_lone_condition_leaves_vegas_own_default() {
    let spec = parse(unit(
        json!("point"),
        json!({
            "size": {"condition": {"test": "datum.a > 1e9", "value": 100}},
            "strokeWidth": {"condition": {"test": "datum.a > 1e9", "value": 5}}
        }),
    ));
    all_close(areas(&spec), &[64.0; 3]);
    close(spec.series[0].marker_border_width_at(0), 1.0);
}

#[test]
fn a_binned_axis_covers_the_bins_without_records() {
    let spec = parse(unit(
        json!("circle"),
        json!({"x": {"field": "a", "type": "quantitative", "bin": {"extent": [0, 100]}}}),
    ));
    assert_eq!((spec.x_axis.min, spec.x_axis.max), (Some(0.0), Some(100.0)));
}

#[test]
fn a_conditional_fill_replaces_the_color_field() {
    let spec = parse(unit(
        json!("circle"),
        json!({
            "color": {"field": "c", "type": "nominal"},
            "fill": {"condition": {"test": "datum.a > 1e9", "value": "red"}}
        }),
    ));
    assert_eq!(spec.series.len(), 1);
    assert!(spec.legend_options.vega_legends.is_empty());
}

#[test]
fn views_share_the_options_of_a_scale() {
    let view = |scale: Value| {
        json!({
            "mark": "circle",
            "encoding": {
                "x": {"field": "a", "type": "quantitative"},
                "y": {"field": "y", "type": "quantitative"},
                "size": {"field": "a", "type": "quantitative", "scale": scale}
            }
        })
    };
    let concat = |views: [Value; 2]| json!({"data": {"values": rows()}, "hconcat": views});
    let drawn = |spec: Value| svg(&parse(spec));
    let range = json!({"range": [10, 90]});
    assert_eq!(
        drawn(concat([view(range.clone()), view(json!({}))])),
        drawn(concat([view(range.clone()), view(range.clone())]))
    );
    let mut different = concat([view(range), view(json!({"range": [1, 2]}))]);
    assert!(error(different.clone()).contains("differs between views"));
    different["resolve"] = json!({"scale": {"size": "independent"}});
    parse(different);
}

#[test]
fn a_conditional_field_inherits_from_the_enclosing_layer() {
    let layer = |own: Value| {
        parse(json!({
            "data": {"values": rows()},
            "encoding": {
                "x": {"field": "a", "type": "quantitative"},
                "y": {"field": "y", "type": "quantitative"},
                "size": {"field": "a", "type": "quantitative", "scale": {"range": [10, 90]}}
            },
            "layer": [{"mark": "circle", "encoding": {"size": own}}]
        }))
    };
    let conditional = json!({"condition": {"test": "datum.a > -1e9", "field": "a"}, "value": 5});
    let full = json!({"field": "a", "type": "quantitative", "scale": {"range": [10, 90]}});
    assert_eq!(svg(&layer(conditional)), svg(&layer(full)));
}

#[test]
fn selections_of_categories_and_of_nothing() {
    let bars =
        |param: Value| {
            let spec = vegalite::parse_value(json!({
            "params": [param],
            "data": {"values": [{"a": "A", "v": 1}, {"a": "B", "v": 2}, {"a": "C", "v": 3}]},
            "mark": "bar",
            "encoding": {
                "x": {"field": "a", "type": "nominal"},
                "y": {"field": "v", "type": "quantitative"},
                "color": {"condition": {"param": "p", "value": "red"}, "value": "blue"}
            }
        }), false).unwrap();
            (0..3)
                .map(|index| rgb(spec.series[0].fill_at(index)))
                .collect::<Vec<_>>()
        };
    let brush = json!({"name": "p", "select": "interval", "value": {"x": ["A", "C"]}});
    assert_eq!(bars(brush), [RED, PLAIN, RED]);
    let nothing = json!({"name": "p", "select": "point", "value": []});
    assert_eq!(bars(nothing), [RED; 3]);
}

#[test]
fn an_encoded_width_draws_outlines_that_the_mark_turns_off() {
    let width = json!({"strokeWidth": {"field": "a", "type": "quantitative", "scale": null}});
    let spec = parse(unit(
        json!({"type": "point", "strokeWidth": 0}),
        width.clone(),
    ));
    close(
        spec.series[0].marker_border_width_at(1),
        rows()[1]["a"].as_f64().unwrap(),
    );
    // A filled symbol without a stroke has no outline to widen.
    let spec = parse(unit(json!("circle"), width));
    close(spec.series[0].marker_border_width_at(1), 0.0);
}

#[test]
fn a_conditional_color_survives_a_shape_field() {
    let spec = parse(unit(
        json!("point"),
        json!({
            "shape": {"field": "c", "type": "nominal"},
            "color": {"condition": {"test": "datum.a > 10", "value": "red"}, "value": "blue"}
        }),
    ));
    // Series A holds the first and the last record.
    let color = |series: usize, point: usize| rgb(spec.series[series].marker_stroke_at(point));
    assert_eq!([color(0, 0), color(1, 0), color(0, 1)], [PLAIN, RED, RED]);
}

#[test]
fn a_selection_on_fields_names_fields() {
    let spec = json!({
        "params": [{"name": "p", "select": {"type": "point", "fields": ["x"]}, "value": [{"x": 1}]}],
        "data": {"values": [{"a": 1, "x": 3}, {"a": 2, "x": 1}]},
        "mark": "circle",
        "encoding": {
            "x": {"field": "a", "type": "quantitative"},
            "y": {"field": "a", "type": "quantitative"},
            "color": {"condition": {"param": "p", "value": "red"}, "value": "blue"}
        }
    });
    let spec = vegalite::parse_value(spec, false).unwrap();
    let colors: Vec<_> = fills(&spec).into_iter().map(rgb).collect();
    assert_eq!(colors, [PLAIN, RED]);
}

#[test]
fn a_parameter_that_selects_nothing_still_leaves_vegas_own_defaults() {
    let nothing = |channel: &str, value: Value| {
        let mut spec = unit(
            json!("point"),
            json!({
                "color": {"field": "c", "type": "nominal"},
                (channel): {"condition": {"param": "p", "empty": false, "value": value}}
            }),
        );
        spec["params"] = json!([{"name": "p", "select": "point"}]);
        vegalite::parse_value(spec, false).unwrap()
    };
    all_close(areas(&nothing("size", json!(200))), &[64.0; 3]);
    let spec = nothing("strokeWidth", json!(5));
    close(spec.series[0].marker_border_width_at(0), 1.0);
    // The outline drops the color field.
    assert_eq!(nothing("stroke", json!("black")).series.len(), 1);
    assert_eq!(nothing("size", json!(200)).series.len(), 2);
}

#[test]
fn a_shared_scale_leaves_out_unscaled_views_and_mixed_bounds() {
    let views = |first: Value, second: Value| {
        let view = |field: &str, scale: Value| {
            json!({
                "mark": "point",
                "encoding": {
                    "x": {"field": "x", "type": "quantitative"},
                    "y": {"field": "y", "type": "quantitative"},
                    "size": {"field": field, "type": "quantitative", "scale": scale}
                }
            })
        };
        json!({
            "data": {"values": rows()},
            "hconcat": [view("a", first), view("b", second)]
        })
    };
    // The unscaled sizes reach 25, the scaled ones 2.5, which is the largest symbol.
    let drawn = |spec| svg(&vegalite::parse_value(spec, false).unwrap());
    let alone = drawn(views(json!(null), json!({"domain": [0, 2.5]})));
    assert_eq!(drawn(views(json!(null), json!({}))), alone);
    for (first, second) in [
        (json!({"rangeMax": 99}), json!({"range": [1, 50]})),
        (json!({"domainMax": 9}), json!({"domain": [0, 50]})),
    ] {
        assert!(error(views(first, second)).contains("differs between views"));
    }
}

#[test]
fn a_field_of_a_layer_child_keeps_the_scale_of_the_layer() {
    let layer = |inner: Value| {
        let mut spec = unit(
            json!("circle"),
            json!({"size": {"field": "b", "type": "quantitative", "scale": {"range": [1, 40]}}}),
        );
        spec.as_object_mut().unwrap().remove("mark");
        spec["layer"] = json!([{"mark": "circle", "encoding": {"size": inner}}]);
        svg(&parse(spec))
    };
    assert_eq!(
        layer(json!({"field": "a"})),
        layer(json!({"field": "a", "type": "quantitative", "scale": {"range": [1, 40]}}))
    );
}

#[test]
fn texts_that_fail_the_test_of_a_field_look_like_the_mark() {
    let field =
        json!({"condition": {"test": "datum.a > 100", "field": "a", "type": "quantitative"}});
    let spec = unit(
        json!({"type": "text", "fontSize": 30, "opacity": 0.9}),
        json!({"text": {"field": "c", "type": "nominal"}, "size": field, "opacity": field}),
    );
    let ChartKind::VegaText(text) = vegalite::parse_value(spec, false).unwrap().kind else {
        panic!("not a text chart");
    };
    for mark in &text.marks {
        close(mark.size, 30.0);
        close(f64::from(mark.fill.a), 0.9);
    }
}

#[test]
fn an_aggregate_does_not_borrow_the_field_of_the_layer() {
    let mut spec = unit(
        json!("point"),
        json!({"size": {"field": "a", "type": "quantitative"}}),
    );
    spec.as_object_mut().unwrap().remove("mark");
    spec["layer"] = json!([{"mark": "point", "encoding": {"size": {"aggregate": "mean"}}}]);
    assert!(error(spec).contains("encoding.size.field is required"));
}

#[test]
fn independent_opacity_scales_have_legends_of_their_own() {
    for operator in ["hconcat", "concat", "layer"] {
        let view = |field: &str| {
            unit(
                json!("point"),
                json!({"opacity": {"field": field, "type": "quantitative"}}),
            )
        };
        let mut spec = json!({(operator): [view("a"), view("b")]});
        let titles = |spec: &Value| {
            let svg = svg(&vegalite::parse_value(spec.clone(), false).unwrap());
            [">a<", ">b<", ">a, b<"].map(|title| svg.contains(title))
        };
        assert_eq!(titles(&spec), [false, false, true], "{operator}");
        spec["resolve"] = json!({"scale": {"opacity": "independent"}});
        assert_eq!(titles(&spec), [true, true, false], "{operator}");
    }
}

#[test]
fn a_fill_field_colors_the_views_of_a_grid() {
    let view = unit(
        json!("circle"),
        json!({"fill": {"field": "c", "type": "nominal"}}),
    );
    let drawn = |operator: &str| svg(&parse(json!({(operator): [view, view]})));
    assert_eq!(drawn("concat"), drawn("hconcat"));
}

#[test]
fn the_fill_of_the_mark_stays_where_a_condition_would_color() {
    let green = (0, 128, 0);
    let mark = json!({"type": "circle", "fill": "green", "color": "blue"});
    let colors = |encoding: Value| -> Vec<_> {
        let spec = vegalite::parse_value(unit(mark.clone(), encoding), false).unwrap();
        fills(&spec).into_iter().map(rgb).collect()
    };
    let constant = json!({"condition": {"test": "datum.a > 10", "value": "red"}});
    assert_eq!(colors(json!({"color": constant})), [green; 3]);
    // `encoding.fill` does replace it.
    assert_eq!(colors(json!({"fill": constant})), [green, RED, RED]);
    let unmet = json!({"condition": {"test": "datum.a > 99", "field": "c", "type": "nominal"}});
    let colors = colors(json!({"color": unmet}));
    assert!(colors.iter().all(|&color| color == green), "{colors:?}");
}

#[test]
fn unscaled_numbers_are_read_only_where_the_test_holds() {
    let field =
        json!({"test": "datum.x == 0", "field": "s", "type": "quantitative", "scale": null});
    let mut spec = unit(
        json!("point"),
        json!({"size": {"condition": field, "value": 4}}),
    );
    spec["data"]["values"][0]["s"] = json!(9);
    let drawn = vegalite::parse_value(spec.clone(), false).unwrap();
    all_close(areas(&drawn), &[9.0, 4.0, 4.0]);
    spec["encoding"]["size"]["condition"]["test"] = json!("datum.x < 2");
    assert!(error(spec).contains("must contain numbers"));
}
