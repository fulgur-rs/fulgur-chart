//! `bin` on `size`, `opacity`, `strokeWidth` and `angle`. The numbers are those of Vega.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn svg(spec: &Value) -> String {
    let chart = vegalite::parse(&spec.to_string(), true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    render_svg(&layout::build_scene(&chart, &measurer), "Noto Sans")
}

fn view(channel: &str, definition: &Value) -> Value {
    json!({
        "mark": "circle",
        "encoding": {
            "x": {"field": "x", "type": "quantitative"},
            "y": {"field": "y", "type": "quantitative"},
            channel: definition,
        },
    })
}

fn with_data(mut spec: Value) -> Value {
    let numbers = [3, 9, 14, 22, 40, 55, 71];
    let mut values: Vec<Value> = numbers
        .iter()
        .enumerate()
        .map(|(x, s)| json!({"x": x, "y": (x * 7) % 11, "s": s, "u": s * 3}))
        .collect();
    values.push(json!({"x": 7, "y": 5, "s": null, "u": null}));
    spec["data"] = json!({"values": values});
    spec
}

/// The number that `name` has on each circle, those of the legend at the end.
fn circles(svg: &str, name: &str) -> Vec<f64> {
    let start = format!(" {name}=\"");
    svg.split("<circle")
        .skip(1)
        .map(|circle| {
            let rest = circle.split(&start).nth(1).unwrap();
            rest.split('"').next().unwrap().parse().unwrap()
        })
        .collect()
}

fn assert_near(actual: &[f64], expected: &[f64]) {
    assert!(
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| (actual - expected).abs() < 0.011),
        "{actual:?} {expected:?}"
    );
}

fn assert_labels(svg: &str, labels: &[&str]) {
    for label in labels {
        assert!(svg.contains(&format!(">{label}<")), "{label}: {svg}");
    }
}

const LABELS: [&str; 5] = [
    "0 \u{2013} 20",
    "20 \u{2013} 40",
    "40 \u{2013} 60",
    "60 \u{2013} 80",
    "s (binned)",
];

#[test]
fn sizes_are_those_of_the_middle_of_the_bins() {
    let spec = with_data(view("size", &json!({"field": "s", "bin": true})));
    let svg = svg(&spec);
    // The record without a number is left out.
    assert_near(
        &circles(&svg, "r"),
        &[
            3.487, 3.487, 3.487, 5.871, 7.535, 7.535, 8.893, 1.0, 4.828, 6.755, 8.242,
        ],
    );
    assert_labels(&svg, &LABELS);
}

#[test]
fn opacities_start_at_the_first_bin() {
    let definition = json!({"field": "s", "bin": true, "type": "quantitative"});
    let svg = svg(&with_data(view("opacity", &definition)));
    assert_near(
        &circles(&svg, "fill-opacity"),
        &[
            0.3625, 0.3625, 0.3625, 0.4875, 0.6125, 0.6125, 0.7375, 0.3, 0.425, 0.55, 0.675,
        ],
    );
    assert_labels(&svg, &LABELS);
}

#[test]
fn a_descending_sort_turns_the_scale_around() {
    for bin in [json!(null), json!(true)] {
        let sorted = json!({"field": "s", "bin": bin, "sort": "descending"});
        let reversed = json!({"field": "s", "bin": bin, "scale": {"reverse": true}});
        let plain = json!({"field": "s", "bin": bin});
        let [sorted, reversed, plain] =
            [sorted, reversed, plain].map(|size| svg(&with_data(view("size", &size))));
        assert_eq!(sorted, reversed);
        assert_ne!(sorted, plain);
    }
}

#[test]
fn the_legend_lists_the_bins_within_the_domain() {
    let definition = json!({
        "field": "s", "bin": true, "scale": {"domain": [20, 60], "clamp": true},
    });
    let svg = svg(&with_data(view("size", &definition)));
    assert_labels(&svg, &["20 \u{2013} 40", "40 \u{2013} 60"]);
    assert!(!svg.contains(">0 \u{2013} 20<"));
    assert!(!svg.contains(">60 \u{2013} 80<"));
}

#[test]
fn numbers_beyond_the_extent_are_left_out() {
    let definition = json!({"field": "s", "bin": {"step": 10, "extent": [0, 50]}});
    let svg = svg(&with_data(view("size", &definition)));
    // Five points and five bins.
    assert_eq!(circles(&svg, "r").len(), 10);
}

#[test]
fn bars_between_two_ends_take_bins_of_opacities() {
    let opacity = json!({"field": "s", "bin": true, "type": "quantitative"});
    for x in [
        json!({"x": {"field": "x", "type": "quantitative"}, "x2": {"field": "u"}}),
        json!({"x": {"field": "x", "bin": true}}),
    ] {
        let mut spec = with_data(json!({"mark": "bar", "encoding": x}));
        spec["encoding"]["y"] = json!({"field": "y", "type": "quantitative"});
        if spec["encoding"].get("x2").is_some() {
            spec["encoding"]["y"]["type"] = "ordinal".into();
        }
        spec["encoding"]["opacity"] = opacity.clone();
        let svg = svg(&spec);
        for opacity in ["0.36", "0.49", "0.61", "0.74"] {
            let opacity = format!("fill-opacity=\"{opacity}\"");
            assert!(svg.contains(&opacity), "{opacity}: {svg}");
        }
        assert_labels(&svg, &LABELS);
    }
}

/// The domain holds the bins of both views, and the legend lists those of the first.
#[test]
fn views_share_the_ends_of_their_bins() {
    let views = ["s", "u"].map(|field| view("size", &json!({"field": field, "bin": true})));
    let svg = svg(&with_data(json!({"layer": views})));
    let legend = circles(&svg, "r").split_off(14);
    assert_near(&legend, &[1.0, 2.853, 3.909, 4.735]);
    assert_labels(&svg, &LABELS[..4]);
}

#[test]
fn what_is_not_drawn_is_an_error() {
    let on = |mark: &str, definition: Value| {
        let mut spec = view("size", &definition);
        spec["mark"] = mark.into();
        spec
    };
    for (spec, expected) in [
        (
            on(
                "circle",
                json!({"field": "s", "bin": true, "type": "ordinal"}),
            ),
            "encoding.size.type",
        ),
        (
            on(
                "circle",
                json!({"field": "s", "bin": true, "aggregate": "mean"}),
            ),
            "encoding.size.bin with aggregate",
        ),
        (
            on(
                "circle",
                json!({"field": "s", "bin": true, "scale": {"type": "quantize"}}),
            ),
            "encoding.size.scale.type",
        ),
        (
            on("circle", json!({"field": "s", "bin": true, "scale": null})),
            "encoding.size.scale",
        ),
        (
            on("trail", json!({"field": "s", "bin": true})),
            "encoding.size.bin is not supported on trail marks",
        ),
        (
            json!({"layer": [
                on("circle", json!({"field": "s", "bin": true})),
                on("point", json!({"field": "u"})),
            ]}),
            "encoding.size.bin makes other numbers",
        ),
    ] {
        for strict in [false, true] {
            let spec = with_data(spec.clone()).to_string();
            let error = vegalite::parse(&spec, strict).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }
}
