//! `bin` on `size`, `opacity`, `strokeWidth` and `angle`. The numbers are those of Vega.
#![cfg(feature = "vegalite")]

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
    for (bin, expected) in [
        (
            json!(true),
            [
                8.893, 8.893, 8.893, 7.535, 5.871, 5.871, 3.487, 9.5, 8.242, 6.755, 4.828,
            ],
        ),
        (
            json!(null),
            [
                9.302, 8.885, 8.525, 7.911, 6.318, 4.594, 1.0, 9.5, 8.069, 6.318, 3.849,
            ],
        ),
    ] {
        let definition = json!({"field": "s", "bin": bin, "sort": "descending"});
        let svg = svg(&with_data(view("size", &definition)));
        assert_near(&circles(&svg, "r"), &expected);
    }
}

/// Vega knows no other order of a scale of numbers.
#[test]
fn other_sorts_mean_nothing_to_numbers() {
    let plain = svg(&with_data(view("size", &json!({"field": "s"}))));
    for sort in [
        json!([40, 3]),
        json!({"field": "y", "order": "descending"}),
        json!(null),
    ] {
        let sorted = view("size", &json!({"field": "s", "sort": sort}));
        assert_eq!(svg(&with_data(sorted)), plain);
    }
}

/// Vega writes the ends of the bins as precisely as ticks between the ends of the domain,
/// which begins at zero.
#[test]
fn labels_are_as_precise_as_the_domain() {
    let mut spec = view("size", &json!({"field": "s", "bin": true}));
    let values = [35.1, 35.3, 35.9].map(|s| json!({"x": s, "y": 1, "s": s}));
    spec["data"] = json!({"values": values});
    let svg = svg(&spec);
    for (label, count) in [
        ("35 \u{2013} 35", 2),
        ("35 \u{2013} 36", 1),
        ("36 \u{2013} 36", 2),
    ] {
        let found = svg.matches(&format!(">{label}<")).count();
        assert_eq!(found, count, "{label}: {svg}");
    }
}

#[test]
fn channels_of_one_field_share_the_legend() {
    let mut spec = view("size", &json!({"field": "s", "bin": true}));
    spec["encoding"]["opacity"] = json!({"field": "s", "type": "quantitative"});
    let both = svg(&with_data(spec.clone()));
    assert_near(&circles(&both, "r")[7..], &[1.0, 4.828, 6.755, 8.242]);
    assert_near(
        &circles(&both, "fill-opacity")[7..],
        &[0.278, 0.425, 0.572, 0.719],
    );
    assert_labels(&both, &LABELS[..4]);
    assert_labels(&both, &["s (binned), s"]);
    spec["encoding"]["opacity"]["legend"] = json!(null);
    let hidden = svg(&with_data(spec));
    assert_eq!(circles(&hidden, "r").len(), 7);
}

/// Vega drops a first symbol that the scale makes zero, and with it the end of the last bin.
#[test]
fn a_legend_leaves_out_a_first_zero() {
    let definition = json!({
        "field": "s", "bin": true, "type": "quantitative", "scale": {"range": [0, 1]},
    });
    let svg = svg(&with_data(view("opacity", &definition)));
    assert_near(&circles(&svg, "fill-opacity")[7..], &[0.25, 0.5, 0.75]);
    assert_labels(&svg, &[LABELS[1], LABELS[2], "\u{2265} 60"]);
    assert!(!svg.contains(LABELS[0]));
}

#[test]
fn the_legend_goes_by_the_whole_domain() {
    let on = |domain: Value| {
        let scale = json!({"domain": domain});
        svg(&with_data(view(
            "size",
            &json!({"field": "s", "bin": true, "scale": scale}),
        )))
    };
    // The range has no partner for the third number.
    assert_labels(&on(json!([0, 20, 80])), &LABELS);
    // A domain that runs down holds no bins, but still scales.
    let down = on(json!([80, 0]));
    assert_near(
        &circles(&down, "r"),
        &[8.893, 8.893, 8.893, 7.535, 5.871, 5.871, 3.487],
    );
    assert_labels(&down, &["s (binned)"]);
}

#[test]
fn a_field_without_numbers_has_no_bins() {
    let mut spec = view("size", &json!({"field": "s", "bin": true}));
    spec["data"] = json!({"values": [{"x": 1, "y": 2, "s": null}]});
    let svg = svg(&spec);
    assert_labels(&svg, &["s (binned)"]);
    assert!(!svg.contains('\u{2013}'), "{svg}");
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
        // A bar takes its ends from the layer around it, too.
        let mut inherited = spec.clone();
        let unit = json!({"mark": "bar", "encoding": {"opacity": opacity}});
        inherited.as_object_mut().unwrap().remove("mark");
        inherited["layer"] = json!([unit]);
        spec["encoding"]["opacity"] = opacity.clone();
        let inherited = svg(&inherited);
        let svg = svg(&spec);
        assert_eq!(
            inherited.matches("fill-opacity").count(),
            svg.matches("fill-opacity").count()
        );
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
            on("trail", json!({"field": "s", "bin": "binned"})),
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
