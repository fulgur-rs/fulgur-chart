//! Chart.js `options.layout.autoPadding`.
//!
//! Chart.js 4.6.2 (`Chart.update`) takes the widest `getMaxOverflow()` of the datasets as
//! the least padding of every side (`layouts.update` → `updateMaxPadding` /
//! `handleMaxPadding`), so large points and bubbles at the edge of the chart area stay on
//! the canvas. The expected edges below were read from `chart.chartArea` in a browser with
//! the same specs (800 x 400 canvas).

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{ChartJsAutoPadding, LayoutPadding};
use fulgur_chart::layout::build_scene;
use fulgur_chart::model::build_model;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// The right end of the rightmost grid line: the right edge of the chart area.
fn rightmost_grid_line(spec: Value) -> f64 {
    let spec = chartjs::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    build_scene(&spec, &measurer)
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::Line { x1, x2, .. } => Some(x1.max(*x2)),
            _ => None,
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

/// The chart area as (left, top, right, bottom) in canvas pixels.
fn chart_area(spec: Value) -> (f64, f64, f64, f64) {
    let spec = chartjs::parse(&spec.to_string(), true).unwrap_or_else(|error| panic!("{error}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let model = build_model(&spec, &measurer);
    let (width, height) = (model.meta.width, model.meta.height);
    let area = model.geometry.expect("cartesian geometry").plot_area;
    (
        area.x * width,
        area.y * height,
        (area.x + area.w) * width,
        (area.y + area.h) * height,
    )
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 0.01
}

fn bubbles(options: Value) -> Value {
    json!({"type": "bubble", "data": {"datasets": [{"label": "A", "data": [
        {"x": 0, "y": 0, "r": 20}, {"x": 10, "y": 10, "r": 20},
        {"x": 0, "y": 10, "r": 5}, {"x": 10, "y": 0, "r": 5}
    ]}]}, "options": options})
}

#[test]
fn widest_overflow_keeps_the_chart_area_off_the_canvas_edge() {
    // Bubbles of radius 20 with a 1 px border: (20 + 1) px from the right edge.
    let (_, _, right, _) = chart_area(bubbles(json!({})));
    assert!(close(right, 779.0), "{right}");
    // A right legend leaves no room at the top: the overflow sets it (21).
    let (_, top, _, _) = chart_area(bubbles(
        json!({"plugins": {"legend": {"position": "right"}}}),
    ));
    assert!(close(top, 21.0), "{top}");
    // A wider border and a larger bubble (radius 40, border 4): 44 px.
    let (_, _, right, bottom) = chart_area(json!({"type": "bubble", "data": {"datasets": [{
        "label": "A", "borderWidth": 4,
        "data": [{"x": 0, "y": 0, "r": 40}, {"x": 10, "y": 10, "r": 3}]
    }]}, "options": {"layout": {"padding": {"left": 50, "top": 5}}}}));
    assert!(close(right, 756.0), "{right}");
    assert!(close(bottom, 356.0), "{bottom}");
}

#[test]
fn layout_padding_and_titles_count_toward_the_room() {
    // 10 px of padding and 11 more from the overflow: the edge stays 21 px in, not 31.
    let (_, _, right, _) = chart_area(bubbles(json!({"layout": {"padding": 10}})));
    assert!(close(right, 779.0), "{right}");
    // A title band taller than the overflow leaves the top where the title puts it.
    let titled = |options: Value| chart_area(bubbles(options)).1;
    let plain = titled(json!({"plugins": {"title": {"display": true, "text": "T"}}}));
    let unpadded = titled(json!({
        "plugins": {"title": {"display": true, "text": "T"}},
        "layout": {"autoPadding": false}
    }));
    assert!(close(plain, unpadded), "{plain} vs {unpadded}");
}

#[test]
fn auto_padding_false_keeps_no_room() {
    let (_, _, padded, _) = chart_area(bubbles(json!({})));
    let (_, _, unpadded, _) = chart_area(bubbles(json!({"layout": {"autoPadding": false}})));
    assert!(unpadded > padded + 10.0, "{unpadded} vs {padded}");
    let spec = chartjs::parse(
        &bubbles(json!({"layout": {"autoPadding": 0}})).to_string(),
        false,
    )
    .unwrap();
    assert!(!spec.chartjs_auto_padding.unwrap().enabled);
    let spec = chartjs::parse(&bubbles(json!({})).to_string(), true).unwrap();
    assert_eq!(
        spec.chartjs_auto_padding,
        Some(ChartJsAutoPadding {
            outside: LayoutPadding::default(),
            hidden_overflow: 0.0,
            enabled: true,
        })
    );
}

#[test]
fn lines_and_scatter_points_overflow_like_their_controllers() {
    // Line: half the widest of the line and its first and last points ((20 + 1) * 2 / 2).
    let line = |radius: Value| {
        chart_area(
            json!({"type": "line", "data": {"labels": ["a", "b", "c"], "datasets": [
            {"label": "A", "data": [0, 5, 10], "pointRadius": radius}
        ]}, "options": {}}),
        )
        .2
    };
    assert!(close(line(json!([20, 2, 20])), 779.0));
    // A large middle point does not count for a line.
    assert!(line(json!([2, 30, 2])) > 779.0);
    // Scatter points (radius 15): (15 + 1) px, with or without `showLine`.
    for show_line in [false, true] {
        let (_, _, right, _) = chart_area(json!({"type": "scatter", "data": {"datasets": [{
            "label": "A", "pointRadius": 15, "showLine": show_line,
            "data": [{"x": 0, "y": 0}, {"x": 10, "y": 10}]
        }]}, "options": {}}));
        assert!(close(right, 784.0), "{show_line}: {right}");
    }
    // A line dataset on a bar chart, vertical and horizontal: (18 + 1) px.
    for index_axis in ["x", "y"] {
        let right = rightmost_grid_line(json!({"type": "bar", "data": {
            "labels": ["a", "b", "c"],
            "datasets": [
                {"label": "A", "data": [1, 5, 10]},
                {"type": "line", "label": "B", "data": [0, 5, 10], "pointRadius": 18}
            ]
        }, "options": {"indexAxis": index_axis}}));
        assert!(close(right, 781.0), "{index_axis}: {right}");
    }
}

fn hidden_scales_line(datasets: Value) -> Value {
    json!({"type": "line", "data": {"labels": ["a", "b", "c"], "datasets": datasets},
    "options": {
        "scales": {"x": {"display": false}, "y": {"display": false}},
        "plugins": {"legend": {"display": false}}
    }})
}

#[test]
fn hidden_datasets_count_toward_the_room() {
    let (_, top, right, _) = chart_area(hidden_scales_line(json!([
        {"label": "A", "data": [1, 2, 3], "pointRadius": 20, "hidden": true},
        {"label": "B", "data": [3, 2, 1]}
    ])));
    assert!(close(top, 21.0), "{top}");
    assert!(close(right, 779.0), "{right}");
}

#[test]
fn the_first_render_counts_no_line_border() {
    // `getMaxOverflow()` runs before the line options resolve: `borderWidth` reads as 0.
    let unpadded = |datasets: Value| {
        let mut spec = hidden_scales_line(datasets);
        spec["options"]["layout"] = json!({"autoPadding": false});
        chart_area(spec)
    };
    let thick = json!([{"label": "A", "data": [1, 2, 3], "pointRadius": 0, "borderWidth": 40}]);
    assert_eq!(
        chart_area(hidden_scales_line(thick.clone())),
        unpadded(thick)
    );
    let empty = json!([
        {"label": "A", "data": [], "borderWidth": 40},
        {"label": "B", "data": [1, 2, 3]}
    ]);
    // The empty dataset adds nothing to the room the other dataset's points take.
    let without_empty = json!([{"label": "B", "data": [1, 2, 3]}]);
    assert_eq!(
        chart_area(hidden_scales_line(empty)),
        chart_area(hidden_scales_line(without_empty))
    );
}

#[test]
fn negative_radii_count_the_hover_radius() {
    // `PointElement.size()`: a negative radius is truthy, so max(-2, 4) + 20.
    let (_, _, right, _) = chart_area(hidden_scales_line(json!([
        {"label": "A", "data": [1, 2, 3], "pointRadius": -2, "pointBorderWidth": 20}
    ])));
    assert!(close(right, 776.0), "{right}");
    // Bubbles take `r` as given: 0 counts nothing, -30 counts max(-30, 4) + 15.
    let (_, _, right, _) = chart_area(json!({"type": "bubble", "data": {"datasets": [{
        "label": "A", "borderWidth": 15,
        "data": [{"x": 0, "y": 0, "r": 0}, {"x": 10, "y": 10, "r": -30}]
    }]}, "options": {
        "scales": {"x": {"display": false}, "y": {"display": false}},
        "plugins": {"legend": {"display": false}}
    }}));
    assert!(close(right, 781.0), "{right}");
}

#[test]
fn titles_and_layout_padding_hold_the_y_labels_end_room() {
    // Chart.js `handleMaxPadding` only moves the chart area in by what the y labels' half
    // line and padding (10.2px) need beyond the room a title or `layout.padding` keeps.
    // Edges read from `chart.chartArea` in a browser (800 x 400 canvas).
    let line = |options: Value| {
        json!({"type": "line", "data": {"labels": ["a", "b", "c"],
            "datasets": [{"label": "A", "data": [1, 2, 3], "pointRadius": 0}]},
            "options": options})
    };
    let (_, top, _, bottom) = chart_area(line(json!({"plugins": {
        "legend": {"display": false}, "title": {"display": true, "text": "Title"}}})));
    assert!(close(top, 34.4), "{top}");
    assert!(close(bottom, 371.6), "{bottom}");
    let (_, top, right, bottom) = chart_area(line(json!({"layout": {"padding": 20},
        "plugins": {"legend": {"display": false}}})));
    assert!(close(top, 20.0), "{top}");
    assert!(close(right, 780.0), "{right}");
    assert!(close(bottom, 351.6), "{bottom}");
    // Without auto padding the padding still counts: max(5, 10.2) at the top.
    let (_, top, _, _) = chart_area(line(json!({"layout": {"padding": 5, "autoPadding": false},
        "plugins": {"legend": {"display": false}}})));
    assert!(close(top, 10.2), "{top}");
}
