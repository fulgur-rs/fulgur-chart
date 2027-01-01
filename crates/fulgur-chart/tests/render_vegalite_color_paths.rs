//! Vega-Lite lines, areas, rules and ticks in the colors of numbers and dates. The expected
//! colors and labels are those of Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

/// The numbers 1, 4 and 9 of `n` on the default scale, and the dates of `k`.
const NUMBERS: [&str; 3] = ["cfe1f2", "7bb6d9", "0a4a90"];
const DATES: [&str; 3] = ["86bcdc", "66a6d0", "3887c0"];

fn records() -> Vec<Value> {
    let kinds = [("2020-01-01", 1), ("2020-02-10", 4), ("2020-04-05", 9)];
    let record = |(k, n): (&str, i32), x: i32| {
        let name = if x == 0 { "a" } else { "b" };
        json!({"k": k, "n": n, "x": x, "c": name, "v": n + x})
    };
    kinds
        .into_iter()
        .flat_map(|kind| [record(kind, 0), record(kind, 1)])
        .collect()
}

fn chart(mark: Value, color: Value) -> Value {
    let name = mark["type"].as_str().or(mark.as_str()).unwrap();
    let mut encoding = json!({
        "x": {"field": "x", "type": "quantitative", "axis": null},
        "color": color
    });
    match name {
        "rule" => {}
        "tick" => encoding["y"] = json!({"field": "c", "type": "nominal", "axis": null}),
        _ => encoding["y"] = json!({"field": "v", "type": "quantitative", "axis": null}),
    }
    json!({
        "width": 200, "height": 200, "data": {"values": records()},
        "mark": mark, "encoding": encoding
    })
}

fn number() -> Value {
    json!({"field": "n", "type": "quantitative"})
}

fn with(mut color: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().unwrap() {
        color[key] = value.clone();
    }
    color
}

fn render(spec: &Value) -> String {
    let text = spec.to_string();
    let lenient = vegalite::parse(&text, false).unwrap_or_else(|e| panic!("{spec}: {e}"));
    vegalite::parse(&text, true).unwrap_or_else(|e| panic!("{spec}: {e}"));
    serde_json::from_str::<VegaLiteSpec>(&text).unwrap_or_else(|e| panic!("{spec}: {e}"));
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let scene = layout::build_scene(&lenient, &measurer);
    render_svg(&scene, "Noto Sans")
}

fn error(spec: &Value) -> String {
    let text = spec.to_string();
    let strict = vegalite::parse(&text, true).unwrap_err();
    assert_eq!(vegalite::parse(&text, false).unwrap_err(), strict);
    strict
}

/// The painted colors of `attribute` on the elements `names`, once each, in order.
fn colors(svg: &str, names: &[&str], attribute: &str) -> Vec<String> {
    let mut colors = Vec::new();
    for element in svg.split('<').skip(1) {
        let name = element.split([' ', '>']).next().unwrap();
        let Some(color) = element.split(&format!(" {attribute}=\"#")).nth(1) else {
            continue;
        };
        let color = color.split('"').next().unwrap().to_owned();
        if names.contains(&name)
            && !["ffffff", "888888", "dddddd"].contains(&color.as_str())
            && !element.contains("opacity=\"0\"")
            && !colors.contains(&color)
        {
            colors.push(color);
        }
    }
    colors
}

fn marks(svg: &str, mark: &str) -> Vec<String> {
    let attribute = if mark == "area" || mark == "tick" {
        "fill"
    } else {
        "stroke"
    };
    let mut colors = colors(svg, &["path", "polyline", "line", "rect"], attribute);
    colors.sort();
    colors
}

fn sorted(colors: &[&str]) -> Vec<String> {
    let mut colors: Vec<String> = colors.iter().map(|color| (*color).to_owned()).collect();
    colors.sort();
    colors
}

fn texts_in(svg: &str) -> Vec<&str> {
    svg.split("<text ")
        .skip(1)
        .filter_map(|text| text.split('>').nth(1)?.split('<').next())
        .collect()
}

#[test]
fn numbers_and_dates_color_every_path() {
    for mark in ["line", "area", "rule", "tick"] {
        let svg = render(&chart(json!(mark), number()));
        assert_eq!(marks(&svg, mark), sorted(&NUMBERS), "{mark}");
        assert_eq!(texts_in(&svg), ["2", "4", "6", "8", "n"], "{mark}");

        let descending = with(number(), json!({"sort": "descending"}));
        let svg = render(&chart(json!(mark), descending));
        assert_eq!(
            marks(&svg, mark),
            sorted(&["cfe1f2", "408ec4", "0a4a90"]),
            "{mark}"
        );

        let color = json!({"field": "k", "type": "temporal"});
        let svg = render(&chart(json!(mark), color));
        assert_eq!(marks(&svg, mark), sorted(&DATES), "{mark}");

        let classes = with(
            number(),
            json!({"scale": {"type": "threshold", "domain": [3]}}),
        );
        let svg = render(&chart(json!(mark), classes));
        assert_eq!(marks(&svg, mark), sorted(&["86bcdc", "3887c0"]), "{mark}");
        assert_eq!(texts_in(&svg), ["3", "n"], "{mark}");
    }
}

#[test]
fn a_line_between_names_takes_numbers() {
    let mut spec = chart(json!("line"), number());
    spec["encoding"]["y"] = json!({"field": "c", "type": "nominal", "axis": null});
    assert_eq!(marks(&render(&spec), "line"), sorted(&NUMBERS));
}

#[test]
fn a_scale_that_fills_and_strokes_has_a_legend_of_symbols() {
    for mark in [
        json!({"type": "line", "point": true}),
        json!({"type": "area", "line": true}),
    ] {
        let svg = render(&chart(mark.clone(), number()));
        assert!(!svg.contains("<linearGradient"), "{mark}");
        assert_eq!(texts_in(&svg), ["2", "4", "6", "8", "n"], "{mark}");
        let classes = with(
            number(),
            json!({"scale": {"type": "threshold", "domain": [3]}}),
        );
        let svg = render(&chart(mark.clone(), classes));
        assert_eq!(texts_in(&svg), ["&lt; 3", "≥ 3", "n"], "{mark}");
    }
    // Hollow points are only stroked, like the line.
    let mark = json!({"type": "line", "point": {"filled": false, "fill": "white"}});
    assert!(render(&chart(mark, number())).contains("<linearGradient"));
}

/// Views that share a scale color their numbers over the numbers of all of them.
#[test]
fn views_share_the_scale_of_their_numbers() {
    for mark in ["line", "area", "rule", "tick"] {
        let view = |name: &str, top: i32| {
            let mut view = chart(json!(name), number());
            for record in view["data"]["values"].as_array_mut().unwrap() {
                if record["n"] == 9 {
                    record["n"] = json!(top);
                }
            }
            view
        };
        let wide = view("rule", 17);
        let views = json!({
            "hconcat": [view(mark, 9), wide],
            "resolve": {"scale": {"color": "shared"}}
        });
        let colors = marks(&render(&views), mark);
        // 9 is halfway between 1 and 17.
        assert!(colors.contains(&"5ba3cf".to_owned()), "{mark}: {colors:?}");
        assert!(colors.contains(&"cfe1f2".to_owned()), "{mark}: {colors:?}");
    }
}

/// The records without a number are not painted, but keep their places.
#[test]
fn a_path_without_a_color_keeps_its_place() {
    let without_nine = |mut spec: Value| {
        for record in spec["data"]["values"].as_array_mut().unwrap() {
            if record["n"] == 9 {
                record["n"] = Value::Null;
            }
        }
        spec
    };
    let points = |svg: &str, tag: &str| -> Vec<String> {
        svg.split(&format!("<{tag} "))
            .skip(1)
            .filter(|element| element.contains("#cfe1f2"))
            .map(|element| {
                let place = if tag == "path" { " d=\"" } else { "points=\"" };
                let element = format!(" {element}");
                element
                    .split(place)
                    .nth(1)
                    .unwrap()
                    .split('"')
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    };
    let mut free = chart(json!("line"), number());
    free["encoding"]["y"] = json!({"field": "v", "type": "ordinal", "axis": null});
    for (spec, tag, mark) in [
        (chart(json!("line"), number()), "polyline", "line"),
        (free, "path", "line"),
    ] {
        let whole = render(&spec);
        let part = render(&without_nine(spec));
        let whole = points(&whole, tag);
        assert_eq!(whole.len(), 1, "{mark}");
        assert_eq!(points(&part, tag), whole, "{mark}");
        assert_eq!(marks(&part, mark), sorted(&["cfe1f2", "0a4a90"]));
    }
    // The stack keeps the room of the records without a color, as it does for names.
    let svg = render(&without_nine(chart(json!("area"), number())));
    assert_eq!(marks(&svg, "area"), sorted(&["cfe1f2", "0a4a90"]));
    let color = json!({"field": "n", "type": "nominal"});
    let named = render(&without_nine(chart(json!("area"), color)));
    let outline = |svg: &str, color: &str| {
        let element = svg
            .split("<path ")
            .skip(1)
            .find(|element| element.contains(color));
        element.unwrap().split('"').nth(1).unwrap().to_owned()
    };
    assert_eq!(outline(&svg, "#cfe1f2"), outline(&named, "#f58518"));
}

#[test]
fn a_path_without_any_color_has_no_legend() {
    for y in ["quantitative", "nominal"] {
        let mut spec = chart(json!("line"), number());
        spec["encoding"]["y"]["type"] = json!(y);
        for record in spec["data"]["values"].as_array_mut().unwrap() {
            record["n"] = Value::Null;
        }
        let svg = render(&spec);
        assert!(marks(&svg, "line").is_empty());
        assert!(texts_in(&svg).is_empty(), "{:?}", texts_in(&svg));
    }
}

/// Vega groups paths by the values themselves, and stacks text in its own order.
#[test]
fn numbers_written_as_text_keep_their_paths() {
    let texts = |mut spec: Value, names: [&str; 3]| {
        for record in spec["data"]["values"].as_array_mut().unwrap() {
            let index = [1, 4, 9].iter().position(|n| record["n"] == *n).unwrap();
            record["n"] = json!(names[index]);
        }
        spec
    };
    for mark in ["line", "area", "trail"] {
        let color = with(number(), json!({"legend": null}));
        let svg = render(&texts(chart(json!(mark), color), ["5", "5.0", "9"]));
        let paths = |svg: &str| svg.matches("#cfe1f2").count() + svg.matches("#0a4a90").count();
        assert_eq!(paths(&svg), 3, "{mark}");
    }
    let area = |names| render(&texts(chart(json!("area"), number()), names));
    let bottom = |svg: &str, color: &str| {
        let path = svg
            .split("<path ")
            .skip(1)
            .find(|path| path.contains(color));
        path.unwrap().contains(" 208 L 8 208 Z")
    };
    // "9" comes after "10" and "100", so it is at the bottom of the stack.
    assert!(bottom(&area(["9", "10", "100"]), "#cfe1f2"));
    assert!(!bottom(&area(["9", "10", "100"]), "#0a4a90"));
}

/// The quantiles count the records, not the texts, also of texts that a transform writes.
#[test]
fn text_colors_keep_their_quantiles_and_come_through_transforms() {
    let quantiles = with(
        number(),
        json!({"scale": {"type": "quantile", "scheme": "blues"}}),
    );
    let mut spec = chart(json!("line"), quantiles);
    let texts = ["1", "4", "4.0"];
    for (index, record) in spec["data"]["values"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        record["n"] = json!([1, 4, 4][index / 2]);
    }
    let numbers = render(&spec);
    for (index, record) in spec["data"]["values"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        record["n"] = json!(texts[index / 2]);
    }
    let svg = render(&spec);
    assert_eq!(texts_in(&svg), texts_in(&numbers));

    let mut spec = chart(json!("line"), with(number(), json!({"legend": null})));
    spec["transform"] = json!([{"calculate": "datum.n == 4 ? '1.0' : '' + datum.n", "as": "n"}]);
    let svg = render(&spec);
    assert_eq!(
        svg.matches("#cfe1f2").count() + svg.matches("#0a4a90").count(),
        3
    );
}

#[test]
fn colors_that_are_no_numbers_are_an_error() {
    for mark in ["line", "area", "rule", "tick"] {
        for value in [json!(true), json!("0x10"), json!("abc"), json!({"a": 1})] {
            let mut spec = chart(json!(mark), number());
            spec["data"]["values"][0]["n"] = value;
            let error = error(&spec);
            assert!(error.contains("encoding.color"), "{mark}: {error}");
        }
    }
    let mut spec = chart(json!("trail"), number());
    spec["data"]["values"][0]["n"] = json!(" ");
    assert!(error(&spec).contains("blank text"));
    let mut spec = chart(json!("line"), number());
    spec["data"]["values"][0]["n"] = json!("4");
    assert!(error(&spec).contains("mix numbers and text"));
    let mut spec = chart(json!("area"), number());
    spec["encoding"]["color"]["field"] = json!("v");
    assert!(error(&spec).contains("the numbers that an area stacks"));
    spec["encoding"]["y"]["stack"] = Value::Null;
    render(&spec);
}

/// Text that spells one number in two ways stays a number for the other channels.
#[test]
fn text_colors_are_numbers_for_other_channels() {
    let mut spec = chart(json!("trail"), number());
    let texts = ["5", "5.0", "9"];
    let records = spec["data"]["values"].as_array_mut().unwrap();
    for (index, record) in records.iter_mut().enumerate() {
        record["n"] = json!(texts[index / 2]);
    }
    for channel in ["x", "y", "size"] {
        let mut spec = spec.clone();
        spec["encoding"][channel] = number();
        render(&spec);
    }
    // Lines and areas keep the texts apart, which the numbers cannot.
    for mark in ["line", "area"] {
        let mut spec = spec.clone();
        spec["mark"] = json!(mark);
        render(&spec);
        let data = spec.as_object_mut().unwrap().remove("data").unwrap();
        let mean = json!({"aggregate": "mean", "field": "n", "type": "quantitative"});
        for encoding in [
            json!({ "y": mean }),
            json!({"y": number(), "color": number()}),
        ] {
            let layers = json!([spec, {"mark": "rule", "encoding": encoding}]);
            let error = error(&json!({"data": data, "layer": layers}));
            assert!(error.contains("write the data as numbers"), "{error}");
        }
    }
}
