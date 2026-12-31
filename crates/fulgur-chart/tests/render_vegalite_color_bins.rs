//! Vega-Lite colors of bins (`encoding.color.bin`). The expected colors and labels are those
//! of Vega 6.4 / Vega-Lite 6.5 for the same specs.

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

/// The colors of the circles, `none` for those without one.
fn marks(spec: &Value) -> Vec<String> {
    let mut spec = spec.clone();
    spec["encoding"]["color"]["legend"] = Value::Null;
    let svg = render(&spec);
    let fill = |element: &str| {
        Some(
            element
                .split("fill=\"")
                .nth(1)?
                .split('"')
                .next()?
                .to_owned(),
        )
    };
    svg.split("<circle ")
        .skip(1)
        .filter_map(fill)
        .map(|fill| fill.trim_start_matches('#').to_owned())
        .collect()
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
        (json!({"type": "ordinal"}), "encoding.color.type"),
        (json!({"scale": {"domain": [0, 100]}}), "scale.domain"),
        (json!({"scale": {"type": "linear"}}), "scale.type"),
        (json!({"aggregate": "mean"}), "aggregate"),
        (
            json!({"bin": {"binned": true, "step": 10}}),
            "encoding.color.bin.step",
        ),
        (
            json!({"bin": "binned", "type": "nominal"}),
            "encoding.color.type",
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

/// Numbers that come in bins have a continuous scale, whatever their type.
#[test]
fn binned_data_has_a_gradient() {
    let number = render(&circles(json!(null), json!({})));
    for bin in [json!("binned"), json!({"binned": true})] {
        let mut spec = circles(bin, json!({}));
        assert_eq!(render(&spec), number);
        let color = spec["encoding"]["color"].as_object_mut().unwrap();
        color.remove("type");
        assert_eq!(render(&spec), number);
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
