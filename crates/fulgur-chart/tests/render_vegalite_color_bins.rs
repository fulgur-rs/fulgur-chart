//! Vega-Lite colors of bins (`encoding.color.bin`). The expected colors and labels are those
//! of Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

const BLUES: [&str; 5] = ["afd1e7", "86bcdc", "5ba3cf", "3887c0", "1b69ad"];

fn chart(mark: Value, bin: Value, extra: Value) -> Value {
    let mut color = json!({"field": "n", "type": "quantitative", "bin": bin});
    for (key, value) in extra.as_object().unwrap() {
        color[key] = value.clone();
    }
    let numbers = [3, 14, 27, 33, 41];
    let values = numbers.iter().enumerate();
    let values = values.map(|(index, n)| json!({"n": n, "x": index, "y": 1, "k": "a"}));
    json!({
        "width": 200, "height": 200,
        "data": {"values": values.collect::<Vec<_>>()},
        "mark": mark,
        "encoding": {
            "x": {"field": "x", "type": "quantitative", "axis": null},
            "y": {"field": "y", "type": "quantitative", "axis": null},
            "color": color
        }
    })
}

fn circles(bin: Value, extra: Value) -> Value {
    chart(json!("circle"), bin, extra)
}

fn render(spec: &Value) -> String {
    let text = spec.to_string();
    let lenient = vegalite::parse(&text, false).unwrap_or_else(|e| panic!("{spec}: {e}"));
    vegalite::parse(&text, true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    serde_json::from_str::<VegaLiteSpec>(&text).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    render_svg(&layout::build_scene(&lenient, &measurer), "Noto Sans")
}

fn error(spec: &Value) -> String {
    let text = spec.to_string();
    let strict = vegalite::parse(&text, true).unwrap_err();
    assert_eq!(vegalite::parse(&text, false).unwrap_err(), strict);
    strict
}

/// The place of each circle from the left and its color, `none` for those without one.
fn placed_marks(spec: &Value) -> Vec<(f64, String)> {
    let mut spec = spec.clone();
    spec["encoding"]["color"]["legend"] = Value::Null;
    let read = |element: &str, key: &str| {
        let value = element.split(&format!("{key}=\"")).nth(1)?;
        Some(value.split('"').next()?.trim_start_matches('#').to_owned())
    };
    let circle = |element: &str| Some((read(element, "cx")?.parse().ok()?, read(element, "fill")?));
    render(&spec)
        .split("<circle ")
        .skip(1)
        .filter_map(circle)
        .collect()
}

/// The colors of the circles in the order they are drawn.
fn marks(spec: &Value) -> Vec<String> {
    let marks = placed_marks(spec).into_iter();
    marks.map(|(_, fill)| fill).collect()
}

/// The colors of the circles from left to right.
fn marks_by_place(spec: &Value) -> Vec<String> {
    let mut marks = placed_marks(spec);
    marks.sort_by(|one, other| one.0.total_cmp(&other.0));
    marks.into_iter().map(|(_, fill)| fill).collect()
}

fn texts(spec: &Value) -> Vec<String> {
    render(spec)
        .split("<text ")
        .skip(1)
        .filter_map(|text| Some(text.split('>').nth(1)?.split('<').next()?.to_owned()))
        .collect()
}

#[test]
fn each_bin_has_one_color() {
    let spec = circles(json!(true), json!({}));
    assert_eq!(marks(&spec), BLUES);
    assert_eq!(texts(&spec), ["10", "20", "30", "40", "n (binned)"]);
    // The colors of bins do not follow a sort.
    let sorted = circles(json!(true), json!({"sort": "descending"}));
    assert_eq!(render(&sorted), render(&spec));
    // Six bins at most, and not ten as on an axis.
    let given = circles(json!({"maxbins": 6}), json!({}));
    assert_eq!(render(&given), render(&spec));
    let halves = circles(json!({"step": 25}), json!({}));
    let two = ["86bcdc", "86bcdc", "3887c0", "3887c0", "3887c0"];
    assert_eq!(marks(&halves), two);
}

#[test]
fn the_scale_takes_other_colors_and_starts_over() {
    let range = json!(["#ff0000", "#00ff00", "#0000ff"]);
    let spec = circles(json!(true), json!({"scale": {"range": range}}));
    let colors = ["ff0000", "00ff00", "0000ff", "ff0000", "00ff00"];
    assert_eq!(marks(&spec), colors);
    let reverse = circles(json!(true), json!({"scale": {"reverse": true}}));
    let mut colors = marks(&reverse);
    colors.reverse();
    assert_eq!(colors, BLUES);
    let named = circles(json!(true), json!({"scale": {"type": "bin-ordinal"}}));
    assert_eq!(marks(&named), BLUES);
}

/// Below the bins there is no color, and above them that of the first one.
#[test]
fn numbers_out_of_the_bins() {
    let spec = circles(json!({"extent": [10, 40], "step": 10}), json!({}));
    let colors = marks(&spec);
    assert_eq!(colors[1..4], ["9cc8e2", "5ba3cf", "2978b8"]);
    assert_eq!(colors.last().unwrap(), "9cc8e2");
    assert_eq!(colors.len(), 5);
}

#[test]
fn symbols_name_both_ends_of_a_bin() {
    let line = json!({"type": "line", "point": true});
    let spec = chart(line.clone(), json!(true), json!({}));
    let labels = ["0 – 10", "10 – 20", "20 – 30", "30 – 40", "40 – 50"];
    assert_eq!(texts(&spec)[..5], labels);
    let chosen = json!({"legend": {"values": [10, 30], "format": ".1f"}});
    let spec = chart(line, json!(true), chosen);
    assert_eq!(texts(&spec)[..2], ["10.0 – 30.0", "≥ 30.0"]);
}

#[test]
fn bars_stack_their_bins() {
    let mut spec = chart(json!("bar"), json!(true), json!({}));
    spec["encoding"]["x"] = json!({"field": "k", "type": "nominal", "axis": null});
    spec["encoding"]["y"] = json!({"aggregate": "count", "axis": null});
    let svg = render(&spec);
    for color in BLUES {
        // One bar and one block of the legend.
        assert_eq!(svg.matches(&format!("#{color}")).count(), 2, "{color}");
    }
}

#[test]
fn views_share_the_scale_of_the_same_bins() {
    let view = |bin: Value| {
        let mut view = circles(bin, json!({}));
        view.as_object_mut().unwrap().remove("data");
        view
    };
    let data = circles(json!(true), json!({}))["data"].clone();
    let both = |bin| json!({"data": data, "hconcat": [view(json!(true)), view(bin)]});
    assert_eq!(texts(&both(json!(true))).len(), 5);
    assert!(error(&both(json!({"step": 5}))).contains("encoding.color.bin makes different bins"));
    let mut own = both(json!({"step": 25}));
    own["resolve"] = json!({"scale": {"color": "independent"}});
    assert_eq!(texts(&own).len(), 7);
}

#[test]
fn what_bins_do_not_take_is_an_error() {
    for (extra, name) in [
        (json!({"type": "temporal"}), "encoding.color.type"),
        (json!({"scale": {"domain": [0, 100]}}), "scale.domain"),
        (json!({"scale": {"type": "linear"}}), "scale.type"),
        (json!({"aggregate": "mean"}), "aggregate"),
        (
            json!({"bin": {"binned": true, "step": 10}}),
            "encoding.color.bin.step",
        ),
    ] {
        let error = error(&circles(json!(true), extra));
        assert!(error.contains(name), "{error}");
    }
    let error = error(&circles(json!({"step": 1e-9}), json!({})));
    assert!(error.contains("more than 1000 bins"), "{error}");
}

/// Records without a number have no color, but keep their place.
#[test]
fn missing_numbers_stay_without_a_color() {
    let mut spec = circles(json!(true), json!({}));
    spec["data"]["values"][3]["n"] = Value::Null;
    let colors = marks(&spec);
    assert_eq!(colors.len(), 5);
    assert_eq!(
        colors
            .iter()
            .filter(|c| BLUES.contains(&c.as_str()))
            .count(),
        4
    );
    spec["encoding"]["color"]["condition"] = json!({"test": "datum.n == null", "value": "#ff0000"});
    assert!(marks(&spec).contains(&"ff0000".to_owned()));

    // The bar of the null reaches as high as another one.
    let mut spec = chart(json!("bar"), json!(true), json!({}));
    spec["data"]["values"] = json!([{"n": 1, "k": "a"}, {"n": null, "k": "b"}, {"k": "b"}]);
    spec["encoding"]["x"] = json!({"field": "k", "type": "nominal"});
    spec["encoding"]["y"] = json!({"aggregate": "count"});
    let labels = texts(&spec);
    assert!(labels.contains(&"b".to_owned()) && labels.contains(&"2.0".to_owned()));
}

/// Numbers that come in bins have a continuous scale, unless their type is a discrete one.
#[test]
fn binned_data_has_a_gradient() {
    let number = render(&circles(json!(null), json!({})));
    for bin in [json!("binned"), json!({"binned": true})] {
        let mut spec = circles(bin, json!({}));
        assert_eq!(render(&spec), number);
        let color = spec["encoding"]["color"].as_object_mut().unwrap();
        color.remove("type");
        assert_eq!(render(&spec), number);
        for kind in ["ordinal", "nominal"] {
            spec["encoding"]["color"]["type"] = kind.into();
            let names = circles(json!(null), json!({"type": kind}));
            assert_eq!(render(&spec), render(&names));
        }
    }
}

/// The numbers that a layer draws from make its bins, before its own `transform`.
#[test]
fn layers_make_bins_before_their_steps() {
    let spec = circles(json!(true), json!({}));
    let layers = |layers: Value| {
        json!({
            "width": 200, "height": 200,
            "data": spec["data"], "encoding": spec["encoding"], "layer": layers
        })
    };
    let only = layers(json!([{"mark": "circle", "transform": [{"filter": "datum.n < 20"}]}]));
    assert_eq!(marks(&only), BLUES[..2]);
    assert_eq!(texts(&only), ["10", "20", "30", "40", "n (binned)"]);

    let changed = layers(json!([
        {"mark": "circle"},
        {"mark": "circle", "transform": [{"calculate": "datum.n * 3", "as": "n"}]}
    ]));
    assert_eq!(marks(&changed), [BLUES, BLUES].concat());

    let grouped = layers(json!([{
        "mark": "circle",
        "transform": [{"aggregate": [{"op": "max", "field": "x", "as": "x"}], "groupby": ["n", "y"]}]
    }]));
    let error = error(&grouped);
    assert!(
        error.contains("transform of the layer that makes new records"),
        "{error}"
    );
}

/// Layers with other data have bins of their own, in the colors of the first layer.
#[test]
fn layers_with_other_data_have_other_bins() {
    let numbers = [1, 3, 5, 7, 9, 12, 17, 24];
    let records = |count: usize| -> Value {
        let numbers = numbers[..count].iter().enumerate();
        numbers
            .map(|(x, n)| json!({"n": n, "x": x, "y": 1}))
            .collect()
    };
    let spec = |first: usize, second: usize| {
        json!({
            "width": 200, "height": 200,
            "encoding": circles(json!(true), json!({}))["encoding"],
            "layer": [
                {"mark": "circle", "data": {"values": records(first)}},
                {"mark": "circle", "data": {"values": records(second)}}
            ]
        })
    };
    // Numbers above the bins of the first layer take its first color.
    for (first, second, colors) in [
        (5, 8, [0, 1, 2, 3, 4, 0, 0, 2, 2, 2, 0, 0, 0]),
        (8, 5, [0, 0, 1, 1, 1, 2, 3, 4, 0, 0, 0, 1, 1]),
    ] {
        assert_eq!(marks(&spec(first, second)), colors.map(|bin| BLUES[bin]));
    }
}

/// A record without a color does not hide another one in its cell.
#[test]
fn cells_show_their_last_color() {
    let rect = |numbers: [Value; 3], bin: Value, extra: Value| {
        let mut spec = chart(json!("rect"), bin, extra);
        let keys = ["a", "b", "a"].iter().zip(numbers);
        let values: Value = keys
            .map(|(k, n)| json!({"k": k, "g": "u", "n": n}))
            .collect();
        spec["data"]["values"] = values;
        spec["encoding"]["x"] = json!({"field": "k", "type": "nominal", "axis": null});
        spec["encoding"]["y"] = json!({"field": "g", "type": "nominal", "axis": null});
        spec["encoding"]["color"]["legend"] = Value::Null;
        render(&spec)
    };
    let missing = rect([json!(5), json!(25), Value::Null], json!(true), json!({}));
    assert!(missing.contains("#bde5b5"), "{missing}");
    let below = json!({"extent": [20, 40]});
    let below = rect([json!(25), json!(35), json!(5)], below, json!({}));
    assert!(below.contains("#69c5be"), "{below}");
    let one = json!({"scale": {"range": ["#123456"]}});
    let one = rect([json!(5), json!(25), json!(6)], json!(true), one);
    assert_eq!(one.matches("#123456").count(), 2);
}

/// Vega-Lite makes layers of a line with points, so that the steps come before the bins.
#[test]
fn overlaid_lines_make_bins_after_their_steps() {
    let spec = |point: Value| {
        json!({
            "width": 200, "height": 200,
            "data": circles(json!(true), json!({}))["data"],
            "encoding": circles(json!(true), json!({}))["encoding"],
            "layer": [{
                "mark": {"type": "line", "point": point},
                "transform": [{"filter": "datum.n < 30"}]
            }]
        })
    };
    let has = |point: Value, label: &str| texts(&spec(point)).iter().any(|text| text == label);
    assert!(has(json!(true), "5 \u{2013} 10") && !has(json!(true), "40 \u{2013} 50"));
    assert!(has(json!(false), "40") && !has(json!(false), "5"));
}

#[test]
fn texts_are_numbers_and_null_options_are_left_out() {
    let mut spec = circles(json!(true), json!({}));
    let numbers = marks(&spec);
    for record in spec["data"]["values"].as_array_mut().unwrap() {
        record["n"] = record["n"].to_string().into();
    }
    spec["encoding"]["color"]
        .as_object_mut()
        .unwrap()
        .remove("type");
    assert_eq!(marks(&spec), numbers);

    let bin = json!({"maxbins": null, "extent": null, "base": null, "binned": null});
    assert_eq!(marks(&circles(bin, json!({}))), numbers);
    let not_nice = |nice: Value| texts(&circles(json!({"nice": nice}), json!({})));
    assert_eq!(not_nice(Value::Null), not_nice(json!(false)));
    let error = error(&circles(json!({"anchor": null}), json!({})));
    assert!(error.contains("encoding.color.bin.anchor"), "{error}");
}

/// With a discrete type, the bins that hold a record are categories in the order of their starts.
#[test]
fn bins_of_a_discrete_type_are_categories() {
    let spec = circles(json!(true), json!({"type": "ordinal"}));
    assert_eq!(marks_by_place(&spec), BLUES);
    let names = ["0 – 10", "10 – 20", "20 – 30", "30 – 40", "40 – 50"];
    assert_eq!(texts(&spec)[..5], names);
    assert_eq!(texts(&spec)[5], "n (binned)");
    let unsorted = circles(json!(true), json!({"type": "ordinal", "sort": null}));
    assert_eq!(render(&unsorted), render(&spec));

    let nominal = circles(json!(true), json!({"type": "nominal"}));
    let palette = ["4c78a8", "f58518", "e45756", "72b7b2", "54a24b"];
    assert_eq!(marks_by_place(&nominal), palette);

    let descending = circles(
        json!(true),
        json!({"type": "ordinal", "sort": "descending"}),
    );
    let (mut colors, mut labels) = (marks_by_place(&descending), texts(&descending));
    colors.reverse();
    labels[..5].reverse();
    assert_eq!(colors, BLUES);
    assert_eq!(labels[..5], names);

    let mut formatted = spec;
    formatted["config"] = json!({"numberFormat": ".1f"});
    assert_eq!(texts(&formatted)[0], "0.0 – 10.0");
}

#[test]
fn only_bins_with_a_record_are_categories() {
    let mut spec = circles(json!({"step": 10}), json!({"type": "ordinal"}));
    spec["data"]["values"][2]["n"] = json!(104);
    let colors = [BLUES[0], BLUES[1], BLUES[4], BLUES[2], BLUES[3]];
    assert_eq!(marks_by_place(&spec), colors);
    let names = ["0 – 10", "10 – 20", "30 – 40", "40 – 50", "100 – 110"];
    assert_eq!(texts(&spec)[..5], names);

    // A missing number is a category of its own, the first one.
    let mut spec = circles(json!(true), json!({"type": "ordinal"}));
    spec["data"]["values"][3]["n"] = Value::Null;
    let colors = [BLUES[1], BLUES[2], BLUES[3], BLUES[0], BLUES[4]];
    assert_eq!(marks_by_place(&spec), colors);
    assert_eq!(texts(&spec)[..2], ["null", "0 – 10"]);
}

/// Bins that begin at inexact numbers have exact names, and are the same in all views.
#[test]
fn names_of_bins_are_short() {
    let mut spec = circles(json!({"step": 0.1}), json!({"type": "ordinal"}));
    let numbers = [0.05, 0.15, 0.35, 0.65, 0.75];
    for (record, number) in spec["data"]["values"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(numbers)
    {
        record["n"] = number.into();
    }
    let names = [
        "0 – 0.1",
        "0.1 – 0.2",
        "0.3 – 0.4",
        "0.6 – 0.7",
        "0.7 – 0.8",
    ];
    assert_eq!(texts(&spec)[..5], names);
    let mut other = spec.clone();
    for record in other["data"]["values"].as_array_mut().unwrap() {
        record["n"] = (record["n"].as_f64().unwrap() - 0.3).into();
    }
    let views = texts(&json!({"hconcat": [spec, other]}));
    let count = |name: &str| views.iter().filter(|text| *text == name).count();
    assert_eq!(count("0.3 – 0.4"), 1, "{views:?}");
    assert_eq!(count("-0.3 – -0.2") + count("\u{2212}0.3 – \u{2212}0.2"), 1);
}

#[test]
fn what_categories_of_bins_do_not_take_is_an_error() {
    for (extra, name) in [
        (json!({"sort": ["a"]}), "encoding.color.sort"),
        (json!({"scale": {"domain": ["0 – 10"]}}), "scale.domain"),
        (json!({"scale": {"type": "bin-ordinal"}}), "scale.type"),
        (json!({"scale": null}), "encoding.color.scale"),
        (json!({"legend": {"values": [10]}}), "legend.values"),
        (json!({"legend": {"format": ".1f"}}), "legend.format"),
        (json!({"bin": {"extent": [10, 40]}}), "encoding.color.bin"),
    ] {
        for kind in ["ordinal", "nominal"] {
            let mut spec = circles(json!(true), extra.clone());
            spec["encoding"]["color"]["type"] = kind.into();
            let error = error(&spec);
            assert!(error.contains(name), "{error}");
        }
    }
    for mark in ["area", "boxplot", "errorbar", "errorband"] {
        let error = error(&chart(json!(mark), json!(true), json!({"type": "ordinal"})));
        let named = format!("discrete type is not supported on {mark} marks");
        assert!(error.contains(&named), "{error}");
    }
}

/// The bins of views with other data can end elsewhere.
#[test]
fn views_with_other_numbers_share_the_order_of_their_bins() {
    let view = |numbers: [f64; 5], sort: &str| {
        let mut view = circles(
            json!({"step": 10}),
            json!({"type": "ordinal", "sort": sort}),
        );
        let records = view["data"]["values"].as_array_mut().unwrap();
        for (record, number) in records.iter_mut().zip(numbers) {
            record["n"] = json!(number);
        }
        view
    };
    let names = |sort: &str| -> Vec<String> {
        let near = view([3.0, 14.0, 25.0, 25.0, 25.0], sort);
        let far = view([14.0, 35.0, 35.0, 35.0, 35.0], sort);
        let texts = texts(&json!({"hconcat": [near, far]})).into_iter();
        texts.filter(|text| text.contains(" – ")).collect()
    };
    let mut expected = ["0 – 10", "10 – 20", "20 – 30", "30 – 40"];
    assert_eq!(names("ascending"), expected);
    expected.reverse();
    assert_eq!(names("descending"), expected);

    // One sort by two fields is not one order.
    let one = view([3.0, 14.0, 25.0, 25.0, 25.0], "x");
    let mut other = one.clone();
    other["encoding"]["x"]["field"] = "y".into();
    assert!(error(&json!({"hconcat": [&one, other]})).contains("cannot share"));

    // A layer inherits the field.
    let inherited = |field: &str| {
        let mut view = one.clone();
        let encoding = view["encoding"].as_object_mut().unwrap();
        let color = encoding.remove("color").unwrap();
        encoding["x"]["field"] = field.into();
        let layer = json!({"mark": view["mark"], "encoding": {"color": color}});
        view.as_object_mut().unwrap().remove("mark");
        view["layer"] = json!([layer]);
        view
    };
    assert!(error(&json!({"hconcat": [inherited("x"), inherited("y")]})).contains("cannot share"));
    assert_eq!(texts(&json!({"hconcat": [inherited("x"), one]})).len(), 4);
}

/// Vega makes one category of the bins with one name, in all views.
#[test]
fn bins_with_one_name_are_one_category() {
    let view = |bin: Value, numbers: [f64; 5]| {
        let mut view = circles(bin, json!({"type": "ordinal"}));
        for (record, number) in view["data"]["values"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(numbers)
        {
            record["n"] = json!(number);
        }
        view
    };
    let names = |spec: &Value| -> Vec<String> {
        let texts = texts(spec).into_iter();
        texts.filter(|text| text.contains(" – ")).collect()
    };
    let mut spec = view(json!({"step": 0.25}), [0.0, 0.25, 0.5, 0.75, 1.0]);
    spec["config"] = json!({"numberFormat": ".0f"});
    assert_eq!(names(&spec), ["0 – 0", "0 – 1", "1 – 1"]);
    let colors = marks_by_place(&spec);
    assert_ne!(colors[1], colors[2]);
    assert_eq!(colors[2], colors[3]);

    // Vega still draws a line for each bin, and aggregates each.
    for mark in ["line", "trail"] {
        let mut lines = spec.clone();
        lines["mark"] = mark.into();
        assert!(error(&lines).contains("config.numberFormat"));
    }
    spec["encoding"]["y"] = json!({"aggregate": "mean", "field": "y", "type": "quantitative"});
    assert!(error(&spec).contains("config.numberFormat"));
    spec["config"] = json!({"numberFormat": ".2f"});
    assert_eq!(names(&spec).len(), 4);

    let bin = json!({"nice": false, "step": 10});
    let views = json!({
        "hconcat": [
            view(bin.clone(), [0.1, 15.0, 25.0, 25.0, 25.0]),
            view(bin, [0.2, 15.0, 35.0, 35.0, 35.0]),
        ],
        "config": {"numberFormat": ".0f"},
    });
    assert_eq!(names(&views), ["0 – 10", "10 – 20", "20 – 30", "30 – 40"]);
}

/// A number format can show more digits than the plain names.
#[test]
fn a_number_format_tells_bins_of_large_numbers_apart() {
    let mut spec = circles(json!({"step": 1}), json!({"type": "ordinal"}));
    let mut large = |start: f64, format: Option<&str>| {
        for (index, record) in (0..).zip(spec["data"]["values"].as_array_mut().unwrap()) {
            record["n"] = json!(start + f64::from(index));
        }
        spec["config"] = json!({"numberFormat": format});
        spec.clone()
    };
    let spec = large(1e12 + 0.25, Some(".0f"));
    assert_eq!(marks_by_place(&spec), BLUES);
    assert_eq!(texts(&spec)[1], "1000000000001 – 1000000000002");
    assert_eq!(marks_by_place(&large(1e15 + 0.25, Some(".0f"))), BLUES);
    // The ends, too, tell plain names apart.
    let names = ["1e+12 – 1e+12", "1e+12 – 1.00000000001e+12"];
    assert_eq!(texts(&large(1e12 + 3.25, None))[..2], names);

    // Bins counted from a far start are those counted from a near one.
    let mut near = circles(json!({"step": 0.1}), json!({"type": "ordinal"}));
    for (index, record) in (1..).zip(near["data"]["values"].as_array_mut().unwrap()) {
        record["n"] = json!(f64::from(index) / 10.0 + 0.05);
    }
    let mut far = near.clone();
    far["data"]["values"][0]["n"] = json!(-9.95);
    let views = json!({"hconcat": [near, far], "config": {"numberFormat": ".1f"}});
    let names: Vec<_> = texts(&views)
        .into_iter()
        .filter(|text| text.contains(" – "))
        .collect();
    assert_eq!(names.len(), 6, "{names:?}");

    for base in [1e5, 1e7, 1e8] {
        let mut near = circles(json!({"step": 0.01}), json!({"type": "ordinal"}));
        for (hundredths, record) in [3.5, 7.5, 11.5, 15.5, 19.5]
            .into_iter()
            .zip(near["data"]["values"].as_array_mut().unwrap())
        {
            record["n"] = json!(base + hundredths / 100.0);
        }
        let mut far = near.clone();
        far["data"]["values"][0]["n"] = json!(base - 0.615);
        let views = json!({"hconcat": [near, far], "config": {"numberFormat": ".2f"}});
        let texts = texts(&views);
        let names = texts.iter().filter(|text| text.contains(" – "));
        assert_eq!(names.count(), 6, "{base}: {texts:?}");
    }
}

/// Bins that start off the steps keep their exact numbers.
#[test]
fn a_number_format_shows_where_bins_start() {
    for (bin, numbers, format, name) in [
        (
            json!({"nice": false, "step": 100_000}),
            [3.0, 123_456.0, 456_789.0, 888_888.0, 999_999.0],
            ",.0f",
            "100,003 – 200,003",
        ),
        (
            json!({"nice": false, "step": 100_000}),
            [0.37, 123_456.0, 456_789.0, 888_888.0, 999_999.0],
            ".2f",
            "100000.37 – 200000.37",
        ),
        (
            json!({"step": 1, "extent": [0.123_456, 9], "nice": false}),
            [0.5, 1.5, 2.5, 3.5, 4.5],
            ".6f",
            "1.123456 – 2.123456",
        ),
    ] {
        let mut spec = circles(bin, json!({"type": "ordinal"}));
        let records = spec["data"]["values"].as_array_mut().unwrap();
        for (record, number) in records.iter_mut().zip(numbers) {
            record["n"] = json!(number);
        }
        spec["config"] = json!({"numberFormat": format});
        assert_eq!(texts(&spec)[1], name);

        // Another table can count the same bins from elsewhere.
        spec.as_object_mut().unwrap().remove("config");
        let mut far = spec.clone();
        far["data"]["values"].as_array_mut().unwrap().truncate(4);
        let views = json!({"hconcat": [spec, far], "config": {"numberFormat": format}});
        let texts = texts(&views);
        let names = texts.iter().filter(|text| text.contains(" – "));
        assert_eq!(names.count(), 5, "{texts:?}");
    }
}

/// Vega orders the bins by name where the views do not agree on what orders them.
#[test]
fn views_share_only_the_same_categories_of_bins() {
    let view = |color: Value| {
        let mut view = circles(json!(true), json!({"type": "ordinal"}));
        for (key, value) in color.as_object().unwrap() {
            view["encoding"]["color"][key] = value.clone();
        }
        view
    };
    let both = |color: Value| json!({"hconcat": [view(json!({})), view(color)]});
    assert_eq!(texts(&both(json!({}))).len(), 6);
    assert_eq!(texts(&both(json!({"sort": "ascending"}))).len(), 6);
    for color in [
        json!({"bin": {"step": 20}}),
        json!({"bin": {"extent": [0, 50]}}),
        json!({"sort": "descending"}),
        json!({"field": "x"}),
        json!({"bin": null}),
        json!({"type": "quantitative"}),
    ] {
        let mut spec = both(color);
        let error = error(&spec);
        assert!(error.contains("cannot share its scale"), "{error}");
        spec["resolve"] = json!({"scale": {"color": "independent"}});
        assert!(texts(&spec).len() > 6);
    }
}

/// A sort by the field of the color takes the smallest number of each category, and not the sum,
/// also where the color shows only the bins.
#[test]
fn sorts_by_the_field_of_the_bins_read_its_numbers() {
    let bars = |records: &[(&str, f64)], kind: &str| {
        let mut spec = chart(json!("bar"), json!({"step": 10}), json!({"type": kind}));
        let records = records.iter();
        let values = records.map(|(k, n)| json!({"k": k, "n": n, "y": 1}));
        spec["data"]["values"] = values.collect::<Vec<_>>().into();
        spec["encoding"]["x"] = json!({"field": "k", "type": "nominal"});
        spec["encoding"]["y"] = json!({"field": "y", "aggregate": "sum", "axis": null});
        spec
    };
    // Four numbers in the first bin add up to more than the one in the second.
    let many = [
        ("A", 5.0),
        ("B", 6.0),
        ("C", 7.0),
        ("D", 8.0),
        ("A", 12.0),
        ("B", 41.0),
    ];
    for (kind, order) in [("ordinal", "ascending"), ("nominal", "descending")] {
        let mut spec = bars(&many, kind);
        spec["encoding"]["color"]["sort"] = json!({"field": "n", "order": order});
        let mut names = ["0 – 10", "10 – 20", "40 – 50"];
        if order == "descending" {
            names.reverse();
        }
        let texts = texts(&spec);
        let shown: Vec<_> = texts.iter().filter(|text| text.contains('–')).collect();
        assert_eq!(shown, names);
    }

    // B has more in total than A, and C the smallest number.
    let places = [("A", 9.0), ("B", 5.0), ("C", 1.0), ("B", 6.0)];
    for kind in ["ordinal", "nominal", "quantitative"] {
        for (sort, order) in [
            (json!("color"), ["C", "B", "A"]),
            (json!("-color"), ["A", "B", "C"]),
            (json!({"encoding": "color"}), ["C", "B", "A"]),
            (json!({"field": "n"}), ["C", "B", "A"]),
        ] {
            let mut spec = bars(&places, kind);
            spec["encoding"]["x"]["sort"] = sort.clone();
            let texts = texts(&spec);
            let shown: Vec<_> = texts.iter().filter(|text| "ABC".contains(*text)).collect();
            assert_eq!(shown, order, "{kind} {sort}");
        }
    }
}
