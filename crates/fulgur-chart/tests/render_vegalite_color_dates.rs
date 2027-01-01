//! Vega-Lite colors of dates, on a continuous scale. The expected colors and labels are those
//! of Vega 6.4 / Vega-Lite 6.5 for the same specs.
#![cfg(feature = "vegalite")]

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout;
use fulgur_chart::schema::vegalite::VegaLiteSpec;
use fulgur_chart::svg::render_svg;
use fulgur_chart::text::TextMeasurer;
use serde_json::{Value, json};

fn chart(mark: &str, color: Value) -> Value {
    let number = match mark {
        "rect" => "nominal",
        _ => "quantitative",
    };
    json!({
        "width": 200, "height": 200,
        "data": {"values": [
            {"c": "a", "k": "2020-01-01", "v": 2},
            {"c": "b", "k": "2020-02-01", "v": 3},
            {"c": "c", "k": "2020-04-01", "v": 1},
            {"c": "d", "k": "2020-06-01", "v": 4}
        ]},
        "mark": mark,
        "encoding": {
            "x": {"field": "c", "type": "nominal", "axis": null},
            "y": {"field": "v", "type": number, "axis": null},
            "color": color
        }
    })
}

fn dates(extra: Value) -> Value {
    let mut color = json!({"field": "k", "type": "temporal"});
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

/// The colors of the elements `name`, but for white ones.
fn fills(svg: &str, name: &str) -> Vec<String> {
    svg.split(&format!("<{name} "))
        .skip(1)
        .filter_map(|element| element.split('>').next()?.split("fill=\"#").nth(1))
        .filter_map(|fill| Some(fill.split('"').next()?.to_owned()))
        .filter(|fill| fill != "ffffff")
        .collect()
}

fn texts(svg: &str) -> Vec<&str> {
    svg.split("<text ")
        .skip(1)
        .filter_map(|text| text.split('>').nth(1)?.split('<').next())
        .collect()
}

#[test]
fn a_date_is_colored_by_its_place_in_time() {
    let expected = ["86bcdc", "77b1d6", "599ccb", "3887c0"];
    let svg = render(&chart("circle", dates(json!({}))));
    assert_eq!(fills(&svg, "circle"), expected);
    assert_eq!(
        texts(&svg),
        [
            "Jan 01, 2020",
            "Feb 01, 2020",
            "Mar 01, 2020",
            "Apr 01, 2020",
            "May 01, 2020",
            "Jun 01, 2020",
            "k"
        ]
    );
    // The same dates as numbers.
    let mut epochs = chart("circle", dates(json!({"legend": null})));
    for (row, date) in [
        1577836800000_i64,
        1580515200000,
        1585699200000,
        1590969600000,
    ]
    .into_iter()
    .enumerate()
    {
        epochs["data"]["values"][row]["k"] = date.into();
    }
    assert_eq!(fills(&render(&epochs), "circle"), expected);
}

#[test]
fn a_time_unit_colors_bars_and_cells_by_its_middle() {
    let unit = json!({"field": "k", "timeUnit": "yearmonth"});
    let circles = render(&chart("circle", unit.clone()));
    assert_eq!(
        fills(&circles, "circle"),
        ["86bcdc", "77b1d6", "599ccb", "3887c0"]
    );
    let labels = texts(&circles);
    assert_eq!((labels[0], labels[5]), ("Jan 2020", "Jun 2020"));

    // Bars and cells last until the start of July.
    let bars = render(&chart("bar", unit.clone()));
    assert_eq!(
        fills(&bars, "rect"),
        ["80b7da", "73afd5", "5a9dcc", "3f8bc2"]
    );
    assert_eq!(texts(&bars)[6..], ["Jul 2020", "k (year-month)"]);
    let mut cells = fills(&render(&chart("rect", unit)), "rect");
    cells.sort();
    assert_eq!(cells, ["2591bc", "3daabc", "65c0bb", "7bcbbb"]);
}

#[test]
fn a_lone_month_has_a_legend_of_symbols() {
    let svg = render(&chart("bar", dates(json!({"timeUnit": "month"}))));
    assert_eq!(
        texts(&svg),
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "k (month)"]
    );
    assert!(!svg.contains("<linearGradient"), "{svg}");
}

#[test]
fn a_scale_of_dates_uses_two_colors() {
    let ramp = |scale: Value| {
        let color = dates(json!({"scale": scale, "legend": null}));
        fills(&render(&chart("circle", color)), "circle")
    };
    let range = json!(["red", "yellow", "green"]);
    assert_eq!(
        ramp(json!({"range": range})),
        ["ff0000", "ff5d00", "ffb400", "ffff00"]
    );
    assert_eq!(
        ramp(json!({"range": range, "reverse": true})),
        ["008000", "439b00", "9dce00", "ffff00"]
    );
}

#[test]
fn a_domain_and_the_labels_of_a_legend_are_dates() {
    let end = json!({"year": 2020, "month": 5});
    for scale in [
        json!({"domain": ["2020-02-01", end], "clamp": true}),
        json!({"type": "time", "domainMin": 1580515200000_i64, "domainMax": "2020-05-01", "clamp": true}),
    ] {
        let color = dates(json!({"scale": scale, "legend": null}));
        assert_eq!(
            fills(&render(&chart("circle", color)), "circle"),
            ["86bcdc", "86bcdc", "5399c9", "3887c0"]
        );
    }
    let values = json!(["2020-02-01", {"year": 2020, "month": "may"}]);
    let legend = json!({"values": values, "format": "%Y/%m"});
    let mut spec = chart("circle", dates(json!({"legend": legend})));
    assert_eq!(texts(&render(&spec)), ["2020/02", "2020/05", "k"]);

    // The default of the config is only for dates without a time unit.
    spec["config"] = json!({"timeFormat": "%y/%m"});
    spec["encoding"]["color"] = dates(json!({}));
    assert_eq!(texts(&render(&spec))[0], "20/01");
    spec["encoding"]["color"]["timeUnit"] = json!("yearmonth");
    assert_eq!(texts(&render(&spec))[0], "Jan 2020");
}

#[test]
fn a_layer_takes_the_dates_of_its_parent() {
    let mut spec = chart("circle", dates(json!({"timeUnit": "yearmonth"})));
    spec.as_object_mut().unwrap().remove("mark");
    spec["layer"] = json!([{"mark": "circle"}]);
    assert_eq!(
        fills(&render(&spec), "circle"),
        ["86bcdc", "77b1d6", "599ccb", "3887c0"]
    );
}

#[test]
fn trails_and_ranged_bars_take_dates() {
    for color in [
        dates(json!({})),
        json!({"field": "k", "timeUnit": "yearmonth"}),
    ] {
        render(&chart("trail", color.clone()));
        for mark in ["bar", "rect"] {
            let mut spec = chart(mark, color.clone());
            spec["encoding"]["y"]["type"] = json!("quantitative");
            spec["encoding"]["y2"] = json!({"field": "w"});
            for row in spec["data"]["values"].as_array_mut().unwrap() {
                row["w"] = json!(1.5);
            }
            let is_unit = color.get("timeUnit").is_some();
            let expected = match (mark, is_unit) {
                ("bar", true) => "80b7da",
                ("bar", false) => "86bcdc",
                (_, true) => "7bcbbb",
                _ => "86d0bb",
            };
            assert_eq!(fills(&render(&spec), "rect")[0], expected, "{mark}");
        }
    }
}

#[test]
fn what_dates_cannot_do_is_an_error() {
    for (extra, message) in [
        (json!({"scale": null}), "scale null needs a field of colors"),
        (
            json!({"scale": {"type": "linear"}}),
            "scale.type must be \"time\"",
        ),
        (json!({"scale": {"domain": ["x", "y"]}}), "scale.domain"),
        (json!({"legend": {"values": ["x"]}}), "legend.values"),
        (json!({"legend": {"format": 3}}), "legend.format"),
        (
            json!({"timeUnit": "month", "aggregate": "max"}),
            "timeUnit with an aggregate",
        ),
        (
            json!({"aggregate": "distinct"}),
            "type must be \"quantitative\"",
        ),
        (
            json!({"timeUnit": "month", "bandPosition": 0}),
            "bandPosition",
        ),
    ] {
        let error = error(&chart("circle", dates(extra)));
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn a_scheme_of_categories_gives_its_first_two_colors() {
    let colors = |extra: Value| {
        let mut color = dates(json!({"legend": null, "scale": {"scheme": "category10"}}));
        for (key, value) in extra.as_object().unwrap() {
            color["scale"][key] = value.clone();
        }
        let fills = fills(&render(&chart("circle", color)), "circle");
        (fills[0].clone(), fills[3].clone())
    };
    let pair = |one: &str, other: &str| (one.to_owned(), other.to_owned());
    assert_eq!(colors(json!({})), pair("1f77b4", "ff7f0e"));
    assert_eq!(colors(json!({"reverse": true})), pair("ff7f0e", "1f77b4"));
    // Dates have no zero.
    assert_eq!(colors(json!({"zero": true})), pair("1f77b4", "ff7f0e"));
}

/// Two views side by side with these marks and colors.
fn pair(one: (&str, Value), other: (&str, Value)) -> Value {
    let [first, second] = [one, other].map(|(mark, color)| {
        let mut view = chart(mark, color);
        view.as_object_mut().unwrap().remove("data");
        view
    });
    json!({"data": chart("bar", json!({}))["data"], "hconcat": [first, second]})
}

#[test]
fn views_share_the_ends_of_all_their_dates() {
    let unit = json!({"field": "k", "timeUnit": "yearmonth"});
    // The scale goes on to the start of July, for the circles too.
    let svg = render(&pair(("circle", dates(json!({}))), ("bar", unit.clone())));
    assert_eq!(
        fills(&svg, "circle"),
        ["86bcdc", "79b3d7", "60a1ce", "4690c5"]
    );
    assert_eq!(
        fills(&svg, "rect"),
        ["80b7da", "73afd5", "5a9dcc", "3f8bc2"]
    );
    // The first view says how the dates are written, and a lone month asks for symbols.
    assert!(texts(&svg).contains(&"Jul 01, 2020"), "{svg}");
    let month = dates(json!({"timeUnit": "month"}));
    let svg = render(&pair(("circle", unit), ("circle", month)));
    assert!(!svg.contains("<linearGradient"), "{svg}");
}

#[test]
fn views_do_not_share_a_scale_of_dates_with_other_values() {
    for (kind, field) in [("nominal", "c"), ("quantitative", "v")] {
        let other = json!({"field": field, "type": kind});
        let svg = render(&pair(("circle", dates(json!({}))), ("circle", other)));
        assert_eq!(
            fills(&svg, "circle")[..4],
            ["86bcdc", "77b1d6", "599ccb", "3887c0"]
        );
        let texts = texts(&svg);
        assert!(texts.contains(&"k") && texts.contains(&field), "{svg}");
    }
}

#[test]
fn many_layers_do_not_multiply_the_work_on_dates() {
    let mut spec = chart("point", dates(json!({"title": "t".repeat(1_000_000)})));
    spec.as_object_mut().unwrap().remove("mark");
    spec["layer"] = json!(vec![json!({"mark": "point"}); 2_000]);
    assert!(error(&spec).contains("encoding.color is too large"));
}

#[test]
fn labels_take_the_colors_of_the_scale_they_share() {
    let mut spec = chart("bar", json!({"field": "k", "timeUnit": "yearmonth"}));
    spec.as_object_mut().unwrap().remove("mark");
    let text = json!({"text": {"field": "c", "type": "nominal"}});
    spec["layer"] = json!([{"mark": "bar"}, {"mark": "text", "encoding": text}]);
    let svg = render(&spec);
    // The start of each month, on a scale that goes to the end of the last one.
    let labels: Vec<_> = fills(&svg, "text").into_iter().take(4).collect();
    assert_eq!(labels, ["86bcdc", "79b3d7", "60a1ce", "4690c5"], "{svg}");
}

#[test]
fn quantiles_beside_dates_count_their_own_numbers() {
    let quantile = json!({
        "field": "v", "type": "quantitative",
        "scale": {"type": "quantile", "scheme": "reds"}
    });
    let alone = fills(&render(&chart("circle", quantile.clone())), "circle");
    let svg = render(&pair(
        ("circle", dates(json!({}))),
        ("circle", quantile.clone()),
    ));
    assert_eq!(fills(&svg, "circle")[4..], alone);
    let svg = render(&pair(("circle", quantile), ("circle", dates(json!({})))));
    assert_eq!(fills(&svg, "circle")[..4], alone);
}
