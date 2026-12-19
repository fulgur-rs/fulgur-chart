//! Vega-Lite `encoding.color.legend`, and charts without a color legend.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, LegendPos};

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
    // The y field name no longer shows up as a legend entry.
    let out = svg(&spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}"#,
    ));
    assert!(!out.contains(">b<"), "{out}");

    // A size legend stays; only the color entries go.
    let sized = parse_both(&spec(
        "point",
        r#"{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"},
            "size":{"field":"b","type":"quantitative"}}"#,
    ));
    assert!(sized.vega_size_legend.is_some());
    assert!(sized.series.iter().all(|series| series.name.is_empty()));

    // A colored chart keeps its legend.
    assert_ne!(parse_both(&colored("bar", "")).legend, LegendPos::None);
}

#[test]
fn null_or_none_hides_the_legend() {
    for mark in ["bar", "line", "point", "square"] {
        for legend in [r#","legend":null"#, r#","legend":{"orient":"none"}"#] {
            let chart = parse_both(&colored(mark, legend));
            assert_eq!(chart.legend, LegendPos::None, "{mark} {legend}");
        }
    }
    // Next to a size legend, only the color entries go.
    let sized = parse_both(&format!(
        r#"{{"mark":"point","data":{DENSE},"encoding":{{"x":{{"field":"b","type":"quantitative"}},
            "y":{{"field":"b","type":"quantitative"}},"size":{{"field":"b","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal","legend":null}}}}}}"#
    ));
    assert!(sized.vega_size_legend.is_some());
    assert_ne!(sized.legend, LegendPos::None);
    assert!(sized.series.iter().all(|series| series.name.is_empty()));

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
    assert_eq!(chart.legend_options.title_font_size, Some(15.0));
    assert_eq!(chart.legend_options.labels_font_size, Some(13.0));
    assert!(chart.legend_options.title_color.is_some());
    assert!(chart.legend_options.labels_color.is_some());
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
fn unsupported_legends_are_rejected_in_both_modes() {
    for (json, message) in [
        (
            colored("bar", r#","legend":{"symbolType":"circle"}"#),
            "encoding.color.legend.symbolType is not supported yet",
        ),
        (
            colored("bar", r#","legend":{"orient":"top-left"}"#),
            "encoding.color.legend.orient top-left is not supported yet",
        ),
        (
            colored("bar", r#","legend":"right""#),
            "encoding.color.legend must be an object or null",
        ),
        (
            colored("bar", r#","legend":{"title":3}"#),
            "encoding.color.legend.title must be a string or null",
        ),
        (
            colored("bar", r#","legend":{"labelFontSize":0}"#),
            "encoding.color.legend.labelFontSize must be a positive number",
        ),
        (
            colored("bar", r#","legend":{"titleColor":"nope"}"#),
            "encoding.color.legend.titleColor nope is not a color",
        ),
        (
            spec(
                "point",
                r#"{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"},
                    "size":{"field":"b","type":"quantitative"},
                    "color":{"field":"c","type":"nominal","legend":{"orient":"right"}}}"#,
            ),
            "encoding.color.legend can only be placed at the top or bottom alongside a size legend yet",
        ),
        (
            format!(
                r#"{{"data":{DATA},"layer":[{{"mark":"bar","encoding":{{"x":{{"field":"a"}},"y":{{"field":"b"}},
                    "color":{{"field":"c","legend":null}}}}}}]}}"#
            ),
            "encoding.color.legend is not supported in layered or concatenated views yet",
        ),
    ] {
        assert_eq!(reject_both(&json), message, "{json}");
    }
}

#[test]
fn quantitative_color_fields_take_only_a_hidden_legend() {
    let quantitative = |legend: &str| {
        spec(
            "point",
            &format!(
                r#"{{"x":{{"field":"b","type":"quantitative"}},"y":{{"field":"b","type":"quantitative"}},
                    "color":{{"field":"b","type":"quantitative"{legend}}}}}"#
            ),
        )
    };
    let json = quantitative(r#","legend":{"orient":"right"}"#);
    assert_eq!(
        reject_both(&json),
        "encoding.color.legend on a quantitative color field (a gradient legend) is not supported yet"
    );
    // serde cannot express the conditional; the JSON Schema document carries it.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    assert_eq!(
        schema["$defs"]["VlLegendColorChannel"]["then"],
        serde_json::json!({"properties": {"legend": {"type": "null"}}})
    );

    // Hiding the legend, or treating the numbers as categories, still works.
    for json in [
        quantitative(r#","legend":null"#),
        spec(
            "point",
            r#"{"x":{"field":"b","type":"quantitative"},"y":{"field":"b","type":"quantitative"},
                "color":{"field":"b","type":"nominal","legend":{"orient":"right"}}}"#,
        ),
    ] {
        parse_both(&json);
        serde_json::from_str::<fulgur_chart::schema::VegaLiteSpec>(&json)
            .unwrap_or_else(|error| panic!("{json}: {error}"));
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
        r#"{"symbolType":"circle"}"#,
        r#"{"orient":"top-left"}"#,
        r#""right""#,
    ] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{"x":{{"field":"a"}},"y":{{"field":"b"}},"color":{{"field":"c","legend":{bad}}}}}}}"#
        );
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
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
