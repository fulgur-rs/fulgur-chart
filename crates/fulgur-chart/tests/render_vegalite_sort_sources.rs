//! Sorts by another channel rank by the field behind it, as Vega-Lite does.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// The one-letter labels of an axis or a legend, in drawing order.
fn names(spec: &Value) -> Vec<String> {
    texts(spec)
        .into_iter()
        .filter(|text| ["A", "B", "C"].contains(&text.as_str()))
        .collect()
}

fn texts(spec: &Value) -> Vec<String> {
    let chart = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let svg = render_svg(&layout::build_scene(&chart, &measurer), "Noto Sans");
    let pieces = svg.split("</text>").filter_map(|piece| {
        let (_, text) = piece.rsplit_once('>')?;
        piece.contains("<text").then(|| text.to_owned())
    });
    pieces.collect()
}

fn chart(mark: &str, encoding: Value) -> Value {
    json!({
        "data": {"values": [
            {"g": "A", "t": "2020-03-01", "n": 1, "v": 5},
            {"g": "A", "t": "2020-03-09", "n": 1, "v": 5},
            {"g": "B", "t": "2020-01-01", "n": 9, "v": 8},
            {"g": "C", "t": "2020-02-01", "n": 5, "v": 1},
            {"g": "C", "t": "2020-02-03", "n": 6, "v": 1},
        ]},
        "mark": mark,
        "encoding": encoding,
    })
}

#[test]
fn a_sort_by_dates_of_a_unit_ranks_by_the_dates() {
    let spec = chart(
        "bar",
        json!({
            "x": {"field": "g", "type": "nominal", "sort": {"encoding": "color"}},
            "y": {"field": "v", "type": "quantitative"},
            "color": {"field": "t", "timeUnit": "month", "type": "ordinal"},
        }),
    );
    assert_eq!(names(&spec), ["B", "C", "A"]);
}

#[test]
fn a_color_of_points_sorts_by_the_values_of_a_discrete_position() {
    let spec = chart(
        "point",
        json!({
            "x": {"field": "n", "type": "ordinal", "sort": "descending"},
            "y": {"field": "v", "type": "quantitative"},
            "color": {"field": "g", "type": "nominal", "sort": "x"},
        }),
    );
    assert_eq!(names(&spec), ["A", "C", "B"]);
}

#[test]
fn a_color_of_slices_sorts_by_their_sums() {
    let theta = json!({"field": "v", "type": "quantitative"});
    let free = json!({"field": "v", "type": "quantitative", "stack": null});
    for (theta, sort, expected) in [
        (&theta, json!({"field": "v"}), ["C", "B", "A"]),
        (&theta, json!({"encoding": "theta"}), ["C", "B", "A"]),
        (&theta, json!({"field": "v", "op": "min"}), ["C", "A", "B"]),
        // Slices that do not stack rank by their smallest record.
        (&free, json!({"field": "v"}), ["C", "A", "B"]),
    ] {
        let color = json!({"field": "g", "type": "nominal", "sort": sort});
        let spec = chart("arc", json!({"theta": theta, "color": color}));
        assert_eq!(names(&spec), expected, "{spec}");
    }
}

/// A count has no type of its own, and lies along x here.
#[test]
fn stacked_counts_lie_along_their_axis_in_a_view_of_several() {
    let bars = chart(
        "bar",
        json!({
            "y": {"field": "g", "type": "nominal"},
            "x": {"aggregate": "count"},
            "color": {"field": "t", "type": "nominal"},
        }),
    );
    let ticks = |spec: &Value| {
        let numbers = texts(spec)
            .into_iter()
            .filter(|text| text.parse::<f64>().is_ok());
        numbers.collect::<Vec<_>>()
    };
    let alone = ticks(&bars);
    assert_eq!(alone.last().map(String::as_str), Some("2.0"));
    assert_eq!(ticks(&json!({"hconcat": [bars]})), alone);
}
