//! Chart.js root `options.color` and `options.font`.
//!
//! Chart.js 4.6.2 reads `options.color` only through the legend defaults
//! (`labels.color` and `title.color` are `(ctx) => ctx.chart.options.color`); axis ticks,
//! the chart title and datalabels route to `Chart.defaults.color` instead. No text reads
//! `options.font`: fonts fall back to `Chart.defaults.font`. Checked with the resolved
//! `chart.legend.options` and `scale.options` of each chart.

use fulgur_chart::frontend::chartjs;
use serde_json::{Value, json};

fn parse(spec: &Value, strict: bool) -> String {
    let parsed =
        chartjs::parse(&spec.to_string(), strict).unwrap_or_else(|error| panic!("{error}\n{spec}"));
    format!("{parsed:?}")
}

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
    json!({"type": kind, "data": data, "options": options})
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
fn root_color_colors_the_legend_labels_and_title() {
    for kind in KINDS {
        let legend_title = json!({"display": true, "text": "Legend"});
        let with_root = chart(
            kind,
            json!({"color": "red", "plugins": {"legend": {"title": legend_title.clone()}}}),
        );
        let mut title = legend_title.clone();
        title["color"] = json!("red");
        let explicit = chart(
            kind,
            json!({"plugins": {"legend": {"labels": {"color": "red"}, "title": title}}}),
        );
        for strict in [false, true] {
            assert_eq!(
                parse(&with_root, strict),
                parse(&explicit, strict),
                "{kind}"
            );
        }
        // Without any legend options the labels still take the root color.
        let bare = chart(kind, json!({"color": "red"}));
        let labels_only = chart(
            kind,
            json!({"plugins": {"legend": {"title": {"color": "red"}, "labels": {"color": "red"}}}}),
        );
        assert_eq!(parse(&bare, true), parse(&labels_only, true), "{kind}");
    }
}

#[test]
fn legend_colors_win_over_the_root_color() {
    let own = json!({"labels": {"color": "blue"}, "title": {"display": true, "text": "T", "color": "green"}});
    let with_root = chart(
        "bar",
        json!({"color": "red", "plugins": {"legend": own.clone()}}),
    );
    let without = chart("bar", json!({"plugins": {"legend": own}}));
    assert_eq!(parse(&with_root, true), parse(&without, true));
}

#[test]
fn root_color_leaves_ticks_and_titles_alone() {
    let options = |color: Option<&str>, legend: Value| {
        let mut options = json!({
            "plugins": {"title": {"display": true, "text": "Title"},
                        "subtitle": {"display": true, "text": "Sub"},
                        "legend": legend},
            "scales": {"y": {"title": {"display": true, "text": "Y"}}}
        });
        if let Some(color) = color {
            options["color"] = json!(color);
        }
        options
    };
    // Only the (hidden) legend takes the root color.
    let with_root = chart("bar", options(Some("red"), json!({"display": false})));
    let legend = json!({"display": false, "labels": {"color": "red"}, "title": {"color": "red"}});
    let without = chart("bar", options(None, legend));
    assert_eq!(parse(&with_root, true), parse(&without, true));
}

#[test]
fn root_font_changes_nothing() {
    for kind in KINDS {
        let font = json!({"family": "serif", "size": 20, "weight": "bold", "style": "italic",
                          "lineHeight": 2});
        let with_font = chart(
            kind,
            json!({"font": font, "plugins": {"title": {"display": true, "text": "T"}}}),
        );
        let without = chart(
            kind,
            json!({"plugins": {"title": {"display": true, "text": "T"}}}),
        );
        for strict in [false, true] {
            assert_eq!(parse(&with_font, strict), parse(&without, strict), "{kind}");
        }
    }
}

#[test]
fn strict_mode_types_the_root_color_and_font() {
    for options in [
        json!({"color": 7}),
        json!({"font": "serif"}),
        json!({"font": {"famliy": "serif"}}),
    ] {
        let spec = chart("bar", options.clone());
        assert!(
            chartjs::parse(&spec.to_string(), true).is_err(),
            "{options}"
        );
        assert!(
            chartjs::parse_value(spec.clone(), true).is_err(),
            "{options}"
        );
        // Outside strict mode Chart.js draws with its defaults.
        assert_eq!(
            parse(&spec, false),
            parse(&chart("bar", json!({})), false),
            "{options}"
        );
    }
}

#[test]
fn root_color_and_font_match_the_published_schema() {
    for kind in KINDS {
        let spec = chart(
            kind,
            json!({"color": "red", "font": {"family": "serif", "size": 14}}),
        );
        serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(spec.clone())
            .unwrap_or_else(|error| panic!("{kind}: {error}"));
        parse(&spec, true);
    }
    let bad = chart("bar", json!({"font": {"famliy": "serif"}}));
    assert!(serde_json::from_value::<fulgur_chart::schema::ChartJsSpec>(bad).is_err());
}
