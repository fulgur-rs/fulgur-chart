//! Vega-Lite `encoding.color.legend`, and charts without a color legend.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, LegendPos, VegaLegendOrient};

const DATA: &str =
    r#"{"values":[{"a":"A","b":28,"c":"x"},{"a":"B","b":55,"c":"y"},{"a":"C","b":43,"c":"x"}]}"#;

fn spec(mark: &str, encoding: &str) -> String {
    format!(r#"{{"width":300,"height":200,"mark":"{mark}","data":{DATA},"encoding":{encoding}}}"#)
}

/// Every category has a value for every color, as colored lines need.
const DENSE: &str = r#"{"values":[{"a":"A","b":28,"c":"x"},{"a":"A","b":10,"c":"y"},{"a":"B","b":55,"c":"x"},{"a":"B","b":20,"c":"y"}]}"#;

fn colored(mark: &str, legend: &str) -> String {
    let x = if matches!(mark, "point" | "circle" | "square") {
        r#"{"field":"b","type":"quantitative"}"#
    } else {
        r#"{"field":"a","type":"nominal"}"#
    };
    format!(
        r#"{{"width":300,"height":200,"mark":"{mark}","data":{DENSE},"encoding":{{"x":{x},"y":{{"field":"b","type":"quantitative"}},"color":{{"field":"c","type":"nominal"{legend}}}}}}}"#
    )
}

fn parse_both(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn reject_both(json: &str) -> String {
    let lenient = vegalite::parse(json, false).expect_err(json);
    let strict = vegalite::parse(json, true).expect_err(json);
    assert_eq!(lenient, strict);
    lenient
}

/// The titles of the chart's legends, in drawing order.
fn titles(spec: &ChartSpec) -> Vec<Option<&str>> {
    spec.legend_options
        .vega_legends
        .iter()
        .map(|legend| legend.title.as_deref())
        .collect()
}

fn svg(json: &str) -> String {
    fulgur_chart::render::render_chart(&parse_both(json))
}

#[test]
fn charts_without_a_color_field_have_no_color_legend() {
    for mark in ["bar", "line", "area", "trail"] {
        let chart = parse_both(&spec(
            mark,
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}"#,
        ));
        assert_eq!(chart.legend, LegendPos::None, "{mark}");
    }
    for mark in ["point", "circle", "square"] {
        let chart = parse_both(&spec(
            mark,
            r#"{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"}}"#,
        ));
        assert_eq!(chart.legend, LegendPos::None, "{mark}");
    }
    // The y field name shows up as the axis title only, not as a legend entry.
    let out = svg(&spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}"#,
    ));
    assert_eq!(out.matches(">b<").count(), 1, "{out}");

    // A size legend stays; only the color entries go.
    let sized = parse_both(&spec(
        "point",
        r#"{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"},
            "size":{"field":"b","type":"quantitative"}}"#,
    ));
    assert_eq!(titles(&sized), [Some("b")]);

    // A colored chart keeps its legend.
    assert_ne!(parse_both(&colored("bar", "")).legend, LegendPos::None);
}

#[test]
fn null_hides_the_legend() {
    for mark in ["bar", "line", "point", "square"] {
        let chart = parse_both(&colored(mark, r#","legend":null"#));
        assert_eq!(chart.legend, LegendPos::None, "{mark}");
    }
    // Next to a size legend, only the color entries go.
    let sized = parse_both(&format!(
        r#"{{"mark":"point","data":{DENSE},"encoding":{{"x":{{"field":"b","type":"quantitative"}},
            "y":{{"field":"b","type":"quantitative"}},"size":{{"field":"b","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal","legend":null}}}}}}"#
    ));
    assert_eq!(titles(&sized), [Some("b")]);

    let out = svg(&colored("bar", r#","legend":null"#));
    assert!(!out.contains(">x<") && !out.contains(">y<"), "{out}");
}

#[test]
fn orient_moves_the_legend() {
    for (orient, expected) in [
        ("top", LegendPos::Top),
        ("bottom", LegendPos::Bottom),
        ("left", LegendPos::Left),
        ("right", LegendPos::Right),
    ] {
        for mark in ["bar", "area", "circle"] {
            let chart = parse_both(&colored(
                mark,
                &format!(r#","legend":{{"orient":"{orient}"}}"#),
            ));
            assert_eq!(chart.legend, expected, "{mark} {orient}");
        }
    }
    // A temporal line keeps its field title when the legend moves.
    let temporal = r#"{"mark":"line","data":{"values":[
        {"t":"2024-01-01","v":1,"g":"p"},{"t":"2024-02-01","v":3,"g":"p"},
        {"t":"2024-01-01","v":2,"g":"q"},{"t":"2024-02-01","v":4,"g":"q"}]},
        "encoding":{"x":{"field":"t","type":"temporal"},"y":{"field":"v","type":"quantitative"},
                    "color":{"field":"g","type":"nominal","legend":{"orient":"top"}}}}"#;
    let chart = parse_both(temporal);
    assert_eq!(chart.legend, LegendPos::Top);
    assert_eq!(chart.legend_title.as_deref(), Some("g"));
    assert!(svg(temporal).contains(">g<"));
}

#[test]
fn titles_and_labels_can_be_styled() {
    let json = colored(
        "bar",
        r##","legend":{"orient":"right","title":"Group","titleColor":"#cc0000","titleFontSize":15,"labelColor":"#00aa00","labelFontSize":13}"##,
    );
    let chart = parse_both(&json);
    assert_eq!(chart.legend_title.as_deref(), Some("Group"));
    assert!(chart.legend_options.title_display);
    assert_eq!(
        chart.legend_options.vega_legends[0].style.title_font_size,
        Some(15.0)
    );
    assert_eq!(
        chart.legend_options.vega_legends[0].style.label_font_size,
        Some(13.0)
    );
    assert!(
        chart.legend_options.vega_legends[0]
            .style
            .title_color
            .is_some()
    );
    assert!(
        chart.legend_options.vega_legends[0]
            .style
            .label_color
            .is_some()
    );
    let out = svg(&json);
    assert!(out.contains(">Group<"), "{out}");
    assert!(out.to_ascii_lowercase().contains("#cc0000"), "{out}");
    assert!(out.to_ascii_lowercase().contains("#00aa00"), "{out}");

    // title: null removes the temporal line's default title.
    let temporal = r#"{"mark":"line","data":{"values":[
        {"t":"2024-01-01","v":1,"g":"p"},{"t":"2024-02-01","v":3,"g":"p"}]},
        "encoding":{"x":{"field":"t","type":"temporal"},"y":{"field":"v","type":"quantitative"},
                    "color":{"field":"g","type":"nominal","legend":{"title":null}}}}"#;
    assert_eq!(parse_both(temporal).legend_title, None);
}

#[test]
fn clip_height_cuts_the_symbols_and_spaces_the_entries_like_vega() {
    let json = |clip: &str| {
        format!(
            r#"{{"data":{{"values":[{{"a":1,"b":100,"k":"x"}},{{"a":2,"b":4000,"k":"y"}},{{"a":3,"b":9000,"k":"z"}}]}},
            "mark":{{"type":"circle","stroke":"black","strokeWidth":1}},"encoding":{{"x":{{"field":"a","type":"quantitative"}},
            "y":{{"field":"k","type":"nominal"}},"size":{{"field":"b","type":"quantitative","legend":{{{clip}}},"scale":{{"rangeMax":5000}}}}}}}}"#
        )
    };
    let labels = |svg: &str| -> Vec<f64> {
        ["0", "2,000", "4,000", "6,000", "8,000"]
            .iter()
            .map(|label| {
                let end = svg.find(&format!(">{label}</text>")).expect(label);
                let start = svg[..end].rfind(" y=\"").unwrap() + 4;
                let rest = &svg[start..];
                rest[..rest.find('"').unwrap()].parse().unwrap()
            })
            .collect()
    };
    let cut = svg(&json(r#""clipHeight":30"#));
    let places = labels(&cut);
    // Entries of 30 pixels, two pixels apart.
    for pair in places.windows(2) {
        assert!((pair[1] - pair[0] - 32.0).abs() < 1e-6, "{places:?}");
    }
    assert_eq!(cut.matches("height=\"30\"").count(), 5, "{cut}");
    // The label of an entry widens the cut.
    assert_eq!(
        svg(&json(r#""clipHeight":4"#))
            .matches("height=\"7\"")
            .count(),
        5
    );
    // Zero is no height.
    assert_eq!(svg(&json(r#""clipHeight":0"#)), svg(&json("")));
    let default = labels(&svg(&json("")));
    assert!(default[4] - default[3] > 60.0, "{default:?}");
}

#[test]
fn legend_titles_go_to_any_side() {
    let title = |options: &str| {
        let json = colored(
            "point",
            &format!(r#","legend":{{"title":"Kind"{options}}}"#),
        );
        let svg = svg(&json);
        let end = svg.find(">Kind</text>").expect("title");
        svg[svg[..end].rfind("<text").unwrap()..end].to_owned()
    };
    let place = |options: &str| -> (f64, f64) {
        let text = title(options);
        let number = |key: &str| {
            let rest = &text[text.find(key).unwrap() + key.len()..];
            rest[..rest.find('"').unwrap()].parse::<f64>().unwrap()
        };
        (number(" x=\""), number(" y=\""))
    };
    let top = place("");
    let bottom = place(r#","titleOrient":"bottom""#);
    assert!(bottom.0 == top.0 && bottom.1 > top.1 + 20.0, "{bottom:?}");
    let right = place(r#","titleOrient":"right""#);
    assert!(right.0 > top.0 + 15.0, "{right:?}");
    // Beside the entries, a title is in the middle by default.
    assert_eq!(
        right,
        place(r#","titleOrient":"right","titleAnchor":"middle""#)
    );
    assert!(place(r#","titleOrient":"left","titleAnchor":"start""#).1 < right.1);
    assert!(title(r#","titleAnchor":"end""#).contains("text-anchor=\"end\""));
    for (option, message) in [
        (r#""titleOrient":"none""#, "titleOrient must be"),
        (r#""titleAnchor":"center""#, "titleAnchor must be"),
        (r#""clipHeight":-1"#, "clipHeight must be a number"),
    ] {
        let error = reject_both(&colored("point", &format!(r#","legend":{{{option}}}"#)));
        assert!(error.contains(message), "{error}");
    }
    // A title beside a color bar runs along it.
    let bar = r#"{"mark":"point","data":{"values":[{"a":1,"b":2},{"a":3,"b":4}]},"encoding":{"x":{"field":"a","type":"quantitative"},"color":{"field":"b","type":"quantitative","legend":{"titleOrient":"left"}}}}"#;
    assert!(svg(bar).contains("rotate(-90"));
}

#[test]
fn unsupported_legends_are_rejected_in_both_modes() {
    for (json, message) in [
        (
            colored("bar", r#","legend":{"symbolDash":10}"#),
            "encoding.color.legend.symbolDash is not supported yet",
        ),
        (
            colored("bar", r#","legend":{"orient":"center"}"#),
            "encoding.color.legend.orient center is not supported yet",
        ),
        (
            colored("bar", r#","legend":"right""#),
            "encoding.color.legend must be an object or null",
        ),
        (
            colored("bar", r#","legend":{"title":3}"#),
            "encoding.color.legend.title must be a string, an array of strings or null",
        ),
        (
            colored("bar", r#","legend":{"labelFontSize":0}"#),
            "encoding.color.legend.labelFontSize must be a positive number",
        ),
        (
            colored("bar", r#","legend":{"columns":1.5}"#),
            "encoding.color.legend.columns must be an integer between 0 and 10000",
        ),
        (
            colored("bar", r#","legend":{"padding":-1}"#),
            "encoding.color.legend.padding must be a number between 0 and 10000",
        ),
        (
            colored("bar", r#","legend":{"direction":"up"}"#),
            "encoding.color.legend.direction must be \"horizontal\" or \"vertical\"",
        ),
        (
            colored("bar", r#","legend":{"titleColor":"nope"}"#),
            "encoding.color.legend.titleColor nope is not a color",
        ),
    ] {
        assert_eq!(reject_both(&json), message, "{json}");
    }
}

#[test]
fn quantitative_color_fields_take_legend_options() {
    for (legend, orient, title) in [
        ("", LegendPos::Right, Some("b")),
        (
            r#","legend":{"orient":"left","title":"Sales"}"#,
            LegendPos::Left,
            Some("Sales"),
        ),
        (r#","legend":null"#, LegendPos::None, None),
    ] {
        let json = spec(
            "point",
            &format!(
                r#"{{"x":{{"field":"b","type":"quantitative"}},"y":{{"field":"b","type":"quantitative"}},
                    "color":{{"field":"b","type":"quantitative"{legend}}}}}"#
            ),
        );
        let parsed = parse_both(&json);
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json)
            .unwrap_or_else(|error| panic!("{json}: {error}"));
        let legends = &parsed.legend_options.vega_legends;
        if orient == LegendPos::None {
            assert!(legends.is_empty(), "{json}");
            continue;
        }
        assert_eq!(legends.len(), 1, "{json}");
        assert_eq!(
            (parsed.legend, legends[0].title.as_deref()),
            (orient, title)
        );
        let gradient = legends[0].gradient.as_ref().expect("a gradient legend");
        assert_eq!((gradient.ramp.min, gradient.ramp.max), (28.0, 55.0));
    }
}

#[test]
fn typed_schema_accepts_color_legends() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    let legend = r##"{"orient":"left","title":"T","titleColor":"#123456","titleFontSize":12,"labelColor":"red","labelFontSize":11}"##;
    let temporal_data = r#"{"values":[{"t":"2024-01-01","v":1,"g":"p"}]}"#;
    for (mark, data, encoding) in [
        (
            "bar",
            DATA,
            format!(
                r#"{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}},"color":{{"field":"c","type":"nominal","legend":{legend}}}}}"#
            ),
        ),
        (
            "bar",
            DATA,
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"},"color":{"field":"c","legend":null}}"#.to_string(),
        ),
        (
            "line",
            DATA,
            format!(
                r#"{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b"}},"color":{{"field":"c","legend":{legend}}}}}"#
            ),
        ),
        (
            "line",
            temporal_data,
            r#"{"x":{"field":"t","type":"temporal"},"y":{"field":"v","type":"quantitative"},"color":{"field":"g","legend":{"title":null,"orient":"none"}}}"#.to_string(),
        ),
        (
            "area",
            DATA,
            format!(
                r#"{{"x":{{"field":"a","type":"ordinal"}},"y":{{"field":"b"}},"color":{{"field":"c","legend":{legend}}}}}"#
            ),
        ),
        (
            "point",
            DATA,
            format!(
                r#"{{"x":{{"field":"b","type":"quantitative"}},"y":{{"field":"b","type":"quantitative"}},"color":{{"field":"c","legend":{legend}}}}}"#
            ),
        ),
        (
            "circle",
            DATA,
            r#"{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"},"color":{"field":"c","legend":{"orient":"bottom"}}}"#.to_string(),
        ),
        (
            "square",
            DATA,
            r#"{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"},"color":{"field":"c","legend":null}}"#.to_string(),
        ),
    ] {
        let json = format!(r#"{{"mark":"{mark}","data":{data},"encoding":{encoding}}}"#);
        let typed: VegaLiteSpec = serde_json::from_str(&json)
            .unwrap_or_else(|error| panic!("{mark} {encoding}: {error}"));
        let expected: serde_json::Value = serde_json::from_str(&encoding).unwrap();
        assert_eq!(
            serde_json::to_value(&typed).unwrap()["encoding"],
            expected,
            "{mark} {encoding}"
        );
    }
    for bad in [
        r#"{"symbolDash":10}"#,
        r#"{"orient":"center"}"#,
        r#""right""#,
    ] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{"x":{{"field":"a"}},"y":{{"field":"b"}},"color":{{"field":"c","legend":{bad}}}}}}}"#
        );
        assert!(
            serde_json::from_str::<fulgur_chart::schema::vegalite::VegaLiteSpec>(&json).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn legend_font_sizes_must_be_positive_in_the_schema() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    for key in ["titleFontSize", "labelFontSize"] {
        assert_eq!(
            schema["$defs"]["VlLegend"]["properties"][key]["exclusiveMinimum"], 0.0,
            "{key}"
        );
    }
    assert!(schema["$defs"]["VlLegend"].get("required").is_none());
}

/// A spec of `mark` whose `color` (or `size`) channel has a `legend`.
fn marked(mark: &str, encoding: &str) -> String {
    format!(
        r#"{{"mark":"{mark}","data":{{"values":[
            {{"a":"A","b":1,"d":3,"c":"X"}},{{"a":"A","b":4,"d":6,"c":"Y"}},
            {{"a":"B","b":2,"d":7,"c":"X"}},{{"a":"B","b":5,"d":9,"c":"Y"}}]}},
            "encoding":{{{encoding}}}}}"#
    )
}

#[test]
fn every_mark_takes_color_legend_options() {
    let c = r#""color":{"field":"c","type":"nominal""#;
    let xy = r#""x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}"#;
    let numbers = r#""text":{"value":"t"},"x":{"field":"b","type":"quantitative"},"y":{"field":"d","type":"quantitative"}"#;
    let ends = r#""x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"},"y2":{"field":"d"}"#;
    let cells = r#""x":{"field":"a","type":"nominal"},"y":{"field":"c","type":"nominal"}"#;
    let number = r#""color":{"field":"b","type":"quantitative""#;
    let range = r#""y":{"field":"a","type":"nominal"},"x":{"field":"b","type":"quantitative"},"x2":{"field":"d"}"#;
    for (mark, position, color) in [
        ("tick", xy, c),
        ("boxplot", xy, c),
        ("errorbar", ends, c),
        ("errorband", ends, c),
        ("text", numbers, c),
        ("rect", cells, c),
        ("rect", cells, number),
        ("rule", range, c),
        ("bar", range, c),
    ] {
        let spec = |legend: &str| {
            let json = marked(mark, &format!(r#"{position},{color},"legend":{legend}}}"#));
            serde_json::from_str::<fulgur_chart::schema::vegalite::VegaLiteSpec>(&json)
                .unwrap_or_else(|error| panic!("{json}: {error}"));
            let strict =
                vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
            assert_eq!(strict, vegalite::parse(&json, false).unwrap());
            strict
        };
        let styled = spec(r#"{"orient":"bottom","title":"Kind","labelFontSize":12}"#);
        let [legend] = &styled.legend_options.vega_legends[..] else {
            panic!("{mark}: {:?}", styled.legend_options.vega_legends);
        };
        assert_eq!(legend.orient, VegaLegendOrient::Bottom, "{mark}");
        assert_eq!(legend.title.as_deref(), Some("Kind"), "{mark}");
        assert_eq!(legend.style.label_font_size, Some(12.0), "{mark}");
        assert!(
            spec("null").legend_options.vega_legends.is_empty(),
            "{mark}"
        );
        // Text marks take no `sort` yet.
        if color == c && mark != "text" {
            let sorted = spec(r#"{"orient":"left"},"sort":"descending""#);
            let legend = &sorted.legend_options.vega_legends[0];
            let labels = legend.entries.iter().map(|entry| entry.label.as_str());
            assert_eq!(labels.collect::<Vec<_>>(), ["Y", "X"], "{mark}");
        }
    }
}

#[test]
fn size_legends_take_the_same_options() {
    let spec = |mark: &str, legend: &str, strict| {
        let x = if mark == "trail" {
            r#""a","type":"ordinal""#
        } else {
            r#""b","type":"quantitative""#
        };
        let json = marked(
            mark,
            &format!(
                r#""x":{{"field":{x}}},"y":{{"field":"d","type":"quantitative"}},
                "size":{{"field":"b","type":"quantitative","legend":{legend}}}"#
            ),
        );
        vegalite::parse(&json, strict)
    };
    for mark in ["point", "square", "trail"] {
        for strict in [false, true] {
            let styled = spec(
                mark,
                r##"{"orient":"left","title":"Big","titleColor":"#cc0000","labelFontSize":12}"##,
                strict,
            )
            .unwrap();
            let [legend] = &styled.legend_options.vega_legends[..] else {
                panic!("{mark}");
            };
            assert_eq!(legend.orient, VegaLegendOrient::Left);
            assert_eq!(legend.title.as_deref(), Some("Big"));
            assert_eq!(legend.style.title_color.map(|color| color.r), Some(0xcc));
            assert_eq!(legend.style.label_font_size, Some(12.0));
            let hidden = spec(mark, "null", strict).unwrap();
            assert!(hidden.legend_options.vega_legends.is_empty());
            let free = spec(mark, r#"{"orient":"none","legendX":-5}"#, strict).unwrap();
            let [legend] = &free.legend_options.vega_legends[..] else {
                panic!("{mark}");
            };
            assert_eq!(legend.orient, VegaLegendOrient::Free);
            assert_eq!(legend.style.position, (Some(-5.0), None));
            assert_eq!(
                spec(mark, r#"{"symbolDash":10}"#, strict).unwrap_err(),
                "encoding.size.legend.symbolDash is not supported yet"
            );
        }
    }
}

#[cfg(feature = "geo")]
#[test]
fn maps_show_a_legend_of_their_colors() {
    let spec = |color: &str| {
        let feature = |x: u32, name: &str, n: u32| {
            format!(
                r#"{{"type":"Feature","properties":{{"name":"{name}","n":{n}}},"geometry":{{"type":"Polygon","coordinates":[[[{x},0],[{x},9],[{},9],[{x},0]]]}}}}"#,
                x + 9
            )
        };
        let json = format!(
            r#"{{"mark":"geoshape","data":{{"values":[{},{}]}},"encoding":{{"color":{{{color}}}}}}}"#,
            feature(0, "West", 3),
            feature(20, "East", 8),
        );
        serde_json::from_str::<fulgur_chart::schema::vegalite::VegaLiteSpec>(&json).expect(&json);
        vegalite::parse(&json, true).unwrap()
    };
    let named = spec(r#""field":"name","type":"nominal","legend":{"orient":"left"}"#);
    let legend = &named.legend_options.vega_legends[0];
    assert_eq!(legend.orient, VegaLegendOrient::Left);
    let labels: Vec<_> = legend
        .entries
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(labels, ["East", "West"]);
    let fulgur_chart::ir::ChartKind::GeoShape { data } = &named.kind else {
        panic!("{:?}", named.kind)
    };
    assert_eq!(data.features[0].fill, legend.entries[1].symbol.fill);
    let numbers = spec(r#""field":"n","type":"quantitative""#);
    let gradient = numbers.legend_options.vega_legends[0]
        .gradient
        .as_ref()
        .unwrap();
    assert_eq!((gradient.ramp.min, gradient.ramp.max), (3.0, 8.0));
    let hidden = spec(r#""field":"n","type":"quantitative","legend":null"#);
    assert!(hidden.legend_options.vega_legends.is_empty());
}

#[test]
fn an_image_draws_no_color_legend() {
    let spec = r#"{"mark":{"type":"image","width":5,"height":5},"data":{"values":[{"x":1,"y":2,"c":"A","src":"data:image/png;base64,AA=="}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"url":{"field":"src"},"color":{"field":"c","type":"nominal"}}}"#;
    let chart = vegalite::parse(spec, false).unwrap();
    assert!(chart.legend_options.vega_legends.is_empty());
    assert_eq!(chart.legend, LegendPos::None);
    assert!(vegalite::parse(spec, true).is_err());
}

#[test]
fn map_categories_follow_the_color_sort() {
    let labels = |sort: &str| {
        let square = |x: u32, v: &str, w: i32| {
            format!(
                r#"{{"type":"Feature","properties":{{"v":"{v}","w":{w}}},"geometry":{{"type":"Polygon","coordinates":[[[{x},0],[{x},9],[{},9],[{x},0]]]}}}}"#,
                x + 9
            )
        };
        // One record holds every feature.
        let json = format!(
            r#"{{"mark":"geoshape","data":{{"values":[{{"geo":{{"type":"FeatureCollection","features":[{},{},{},{}]}}}}]}},"encoding":{{"shape":{{"field":"geo","type":"geojson"}},"color":{{"field":"v","type":"nominal"{sort}}}}}}}"#,
            square(0, "b", 1),
            square(10, "c", 5),
            square(20, "a", 3),
            square(30, "b", 3),
        );
        let chart = vegalite::parse(&json, false).unwrap();
        chart.legend_options.vega_legends[0]
            .entries
            .iter()
            .map(|entry| entry.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(""), ["a", "b", "c"]);
    assert_eq!(labels(r#","sort":"descending""#), ["c", "b", "a"]);
    assert_eq!(labels(r#","sort":null"#), ["b", "c", "a"]);
    assert_eq!(labels(r#","sort":["c"]"#), ["c", "b", "a"]);
    assert_eq!(
        labels(r#","sort":{"field":"w","op":"min"}"#),
        ["b", "a", "c"]
    );
    assert_eq!(
        labels(r#","sort":{"field":"w","op":"sum","order":"descending"}"#),
        ["c", "b", "a"]
    );
    // The records' geometry ranks nothing: the categories keep the data order.
    assert_eq!(
        labels(r#","sort":{"field":"geo","op":"min"}"#),
        ["b", "c", "a"]
    );
}

#[test]
fn the_schema_accepts_what_the_renderer_does() {
    for (legend, valid) in [
        (
            r#"{"orient":"bottom-left","direction":"vertical","columns":2}"#,
            true,
        ),
        (
            r#"{"symbolType":"triangle-up","symbolSize":200,"symbolStrokeWidth":2,"symbolLimit":0}"#,
            true,
        ),
        (
            r#"{"symbolType":"stroke","rowPadding":1,"columnPadding":2,"offset":3,"padding":4}"#,
            true,
        ),
        (
            r#"{"titleLimit":50,"titlePadding":1,"labelLimit":50,"labelOffset":1,"columns":null}"#,
            true,
        ),
        (r#"{"gradientLength":50,"gradientThickness":4}"#, true),
        (r#"{"orient":"center"}"#, false),
        (r#"{"direction":"up"}"#, false),
        (r#"{"symbolType":"arrow"}"#, true),
        (r#"{"symbolType":"M-1 0L1 0L0 1Z"}"#, true),
        (r#"{"symbolType":"star"}"#, false),
    ] {
        let json = colored("bar", &format!(r#","legend":{legend}"#));
        for strict in [false, true] {
            assert_eq!(vegalite::parse(&json, strict).is_ok(), valid, "{legend}");
        }
        let schema = serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json);
        assert_eq!(schema.is_ok(), valid, "{legend}");
    }
}
