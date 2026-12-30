//! Chart.js `options.layout.padding`.
//!
//! Chart.js 4.6.2 lays every box out in the canvas less the padding (`layouts.update`:
//! `availableWidth = width - padding.width`, boxes start at `padding.left` /
//! `padding.top`), so a padded chart is the unpadded chart of the smaller canvas, moved in
//! by the left and top sides. The padding values follow `toPadding` (checked with
//! `Chart.helpers.toPadding`).

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{ChartSpec, LayoutPadding, SizeMode};
use fulgur_chart::layout::{build_scene, chart_size};
use fulgur_chart::model::build_model;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn chart(kind: &str, options: Value) -> Value {
    let data = match kind {
        "scatter" | "bubble" => json!({"datasets": [
            {"label": "A", "data": [{"x": 1, "y": 2, "r": 3}, {"x": 2, "y": 1, "r": 4}]}
        ]}),
        "matrix" => json!({"datasets": [
            {"label": "A", "data": [{"x": "a", "y": "p", "v": 1}, {"x": "b", "y": "p", "v": 2}]}
        ]}),
        _ => json!({"labels": ["a", "b", "c"], "datasets": [
            {"label": "A", "data": [1, 3, 2]},
            {"label": "B", "data": [2, 1, 3]}
        ]}),
    };
    // Fill the 800×450 container, so every chart type has the same canvas to pad.
    let mut options = options;
    if let Some(options) = options.as_object_mut() {
        options
            .entry("maintainAspectRatio")
            .or_insert(Value::Bool(false));
    }
    json!({"type": kind, "data": data, "options": options})
}

fn parse(spec: &Value, strict: bool) -> ChartSpec {
    chartjs::parse(&spec.to_string(), strict).unwrap_or_else(|error| panic!("{error}\n{spec}"))
}

fn padding(value: Value) -> Option<LayoutPadding> {
    parse(&chart("bar", json!({"layout": {"padding": value}})), false).layout_padding
}

fn sides(top: f64, right: f64, bottom: f64, left: f64) -> Option<LayoutPadding> {
    Some(LayoutPadding {
        top,
        right,
        bottom,
        left,
    })
}

const KINDS: &[&str] = &[
    "bar",
    "line",
    "scatter",
    "bubble",
    "radar",
    "pie",
    "doughnut",
    "polarArea",
    "matrix",
];

#[test]
fn padding_values_follow_chart_js_to_padding() {
    assert_eq!(padding(json!(10)), sides(10.0, 10.0, 10.0, 10.0));
    assert_eq!(padding(json!("12")), sides(12.0, 12.0, 12.0, 12.0));
    assert_eq!(padding(json!(-5)), sides(-5.0, -5.0, -5.0, -5.0));
    assert_eq!(padding(json!({"top": 5})), sides(5.0, 0.0, 0.0, 0.0));
    assert_eq!(
        padding(json!({"x": 3, "y": 4, "left": 1})),
        sides(4.0, 3.0, 4.0, 1.0)
    );
    assert_eq!(padding(json!({"top": "7"})), sides(7.0, 0.0, 0.0, 0.0));
    for none in [
        json!(null),
        json!("abc"),
        json!([1, 2]),
        json!(0),
        json!({}),
    ] {
        assert_eq!(padding(none.clone()), None, "{none}");
    }
    assert_eq!(
        parse(&chart("bar", json!({"layout": {}})), false).layout_padding,
        None
    );
}

/// The padded chart draws the chart of the canvas less the padding, moved in by the left
/// and top sides.
#[test]
fn padded_charts_draw_the_smaller_chart_moved_in() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for kind in KINDS {
        let titles = json!({"title": {"display": true, "text": "Title"}});
        let padded = parse(
            &chart(
                kind,
                json!({"plugins": titles.clone(),
                       "layout": {"padding": {"left": 60, "top": 30, "right": 10, "bottom": 40}}}),
            ),
            true,
        );
        let mut inner = parse(&chart(kind, json!({"plugins": titles})), true);
        inner.width -= 70.0;
        inner.height -= 70.0;
        // The padding counts as room the edge labels and points may use.
        inner.chartjs_auto_padding =
            inner
                .chartjs_auto_padding
                .map(|auto| fulgur_chart::ir::ChartJsAutoPadding {
                    outside: fulgur_chart::ir::LayoutPadding {
                        left: 60.0,
                        top: 30.0,
                        right: 10.0,
                        bottom: 40.0,
                    },
                    ..auto
                });

        let scene = build_scene(&padded, &measurer);
        assert_eq!((scene.width, scene.height), (800.0, 450.0), "{kind}");
        let [
            Prim::Group {
                translate_x,
                translate_y,
                clip: None,
                children,
            },
        ] = scene.items.as_slice()
        else {
            panic!("{kind}: one translated group expected");
        };
        assert_eq!((*translate_x, *translate_y), (60.0, 30.0), "{kind}");
        assert_eq!(children, &build_scene(&inner, &measurer).items, "{kind}");
        let size = chart_size(&padded, &measurer);
        assert_eq!((size.width, size.height), (800.0, 450.0), "{kind}");
    }
}

#[test]
fn padding_larger_than_the_canvas_leaves_an_empty_chart_area() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    for kind in KINDS {
        let spec = parse(&chart(kind, json!({"layout": {"padding": 1000}})), true);
        let scene = build_scene(&spec, &measurer);
        assert_eq!((scene.width, scene.height), (800.0, 450.0), "{kind}");
    }
}

#[test]
fn the_theme_background_fills_the_padding() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let spec = parse(
        &chart(
            "bar",
            json!({"layout": {"padding": 20}, "theme": {"backgroundColor": "#fafafa"}}),
        ),
        true,
    );
    let scene = build_scene(&spec, &measurer);
    let Prim::Rect { x, y, w, h, .. } = &scene.items[0] else {
        panic!("background first");
    };
    assert_eq!((*x, *y, *w, *h), (0.0, 0.0, 800.0, 450.0));
    let Prim::Group { children, .. } = &scene.items[1] else {
        panic!("padded chart second");
    };
    assert!(
        !matches!(children.first(), Some(Prim::Rect { w, h, .. }) if *w == 760.0 && *h == 410.0),
        "the inner chart paints no second background"
    );
}

#[test]
fn plot_area_mode_grows_the_output_by_the_padding() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let options = |padding: Value| json!({"layout": {"padding": padding}});
    let mut padded = parse(&chart("line", options(json!({"left": 15, "top": 5}))), true);
    padded.size_mode = SizeMode::PlotArea;
    let mut plain = parse(&chart("line", json!({})), true);
    plain.size_mode = SizeMode::PlotArea;

    let plain_size = chart_size(&plain, &measurer);
    let size = chart_size(&padded, &measurer);
    assert_eq!(
        (size.width, size.height),
        (plain_size.width + 15.0, plain_size.height + 5.0)
    );
    let scene = build_scene(&padded, &measurer);
    assert_eq!((scene.width, scene.height), (size.width, size.height));
}

#[test]
fn the_model_plot_area_moves_with_the_padding() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let padded = parse(
        &chart(
            "bar",
            json!({"layout": {"padding": {"left": 80, "top": 50}}}),
        ),
        true,
    );
    let mut inner = parse(&chart("bar", json!({})), true);
    inner.width -= 80.0;
    inner.height -= 50.0;
    let area = build_model(&padded, &measurer).geometry.unwrap().plot_area;
    let inner_area = build_model(&inner, &measurer).geometry.unwrap().plot_area;
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(close(area.x * 800.0, inner_area.x * 720.0 + 80.0));
    assert!(close(area.y * 450.0, inner_area.y * 400.0 + 50.0));
    assert!(close(area.w * 800.0, inner_area.w * 720.0));
    assert!(close(area.h * 450.0, inner_area.h * 400.0));
}

#[test]
fn strict_mode_types_the_layout_options() {
    for layout in [
        json!({"padding": "10"}),
        json!({"padding": {"topp": 1}}),
        json!({"autoPadding": "no"}),
        json!(3),
    ] {
        let spec = chart("bar", json!({"layout": layout}));
        assert!(chartjs::parse(&spec.to_string(), true).is_err(), "{layout}");
        assert!(
            chartjs::parse_value(spec.clone(), true).is_err(),
            "{layout}"
        );
        chartjs::parse(&spec.to_string(), false).unwrap();
    }
}

#[test]
fn layout_matches_the_published_schema() {
    for kind in KINDS {
        for padding in [
            json!(8),
            json!({"top": 1, "right": 2, "bottom": 3, "left": 4, "x": 5, "y": 6}),
        ] {
            let spec = chart(kind, json!({"layout": {"padding": padding}}));
            serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(spec.clone())
                .unwrap_or_else(|error| panic!("{kind}: {error}"));
            parse(&spec, true);
        }
    }
    let bad = chart("bar", json!({"layout": {"padding": {"topp": 1}}}));
    assert!(serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(bad).is_err());
}

/// The model's ticks are those of the rendered (smaller) chart.
#[test]
fn the_model_axes_use_the_padded_chart() {
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let points: Vec<Value> = (0..=10)
        .map(|day| json!({"x": day * 86_400_000_i64, "y": day}))
        .collect();
    let spec = |options: Value| {
        json!({"type": "scatter",
               "data": {"datasets": [{"label": "A", "data": points.clone()}]},
               "options": options})
    };
    let time_x = json!({"x": {"type": "time"}});
    let padded = parse(
        &spec(json!({"scales": time_x.clone(), "layout": {"padding": {"left": 600}}})),
        false,
    );
    let mut inner = parse(&spec(json!({"scales": time_x})), false);
    inner.width -= 600.0;
    let padded_model = build_model(&padded, &measurer);
    let inner_model = build_model(&inner, &measurer);
    assert_eq!(
        serde_json::to_value(&padded_model.axes).unwrap(),
        serde_json::to_value(&inner_model.axes).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&padded_model.counts).unwrap(),
        serde_json::to_value(&inner_model.counts).unwrap()
    );
}
