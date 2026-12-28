//! Vega-Lite mark style properties (`color`, `fill`, `stroke`, opacities, `strokeWidth`,
//! `filled`).

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartSpec, Color};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const DATA: &str =
    r#"{"values":[{"a":"A","b":28,"c":"x"},{"a":"B","b":55,"c":"y"},{"a":"C","b":43,"c":"x"}]}"#;

const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 1.0,
};
const GREEN: Color = Color {
    r: 0,
    g: 128,
    b: 0,
    a: 1.0,
};

fn spec(mark: &str, props: &str, color_field: bool) -> String {
    let x = if matches!(mark, "point" | "circle" | "square") {
        r#"{"field":"b","type":"quantitative"}"#
    } else {
        r#"{"field":"a","type":"nominal"}"#
    };
    let color = if color_field {
        r#","color":{"field":"c","type":"nominal"}"#
    } else {
        ""
    };
    format!(
        r#"{{"width":300,"height":200,"mark":{{"type":"{mark}"{props}}},"data":{DATA},
            "encoding":{{"x":{x},"y":{{"field":"b","type":"quantitative"}}{color}}}}}"#
    )
}

fn parse_both(json: &str) -> ChartSpec {
    serde_json::from_str::<VegaLiteSpec>(json)
        .unwrap_or_else(|error| panic!("typed schema rejected {json}: {error}"));
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn with_alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

fn default_alpha(mark: &str) -> f32 {
    if matches!(mark, "point" | "circle" | "square") {
        0.7
    } else {
        1.0
    }
}

#[test]
fn symbols_follow_the_vega_lite_defaults() {
    // Points are hollow with a 2px outline, circles and squares filled without one.
    for (mark, hollow, width) in [
        ("point", true, 2.0),
        ("circle", false, 0.0),
        ("square", false, 0.0),
    ] {
        let parsed = parse_both(&encoded(mark, "", ""));
        let series = &parsed.series[0];
        assert_eq!(series.fill[0].a, if hollow { 0.0 } else { 0.7 }, "{mark}");
        assert_eq!(series.stroke[0].a, 0.7, "{mark}");
        assert_eq!(series.stroke_width, width, "{mark}");
        assert_eq!(series.point_radius, Some(30f64.sqrt() / 2.0), "{mark}");
    }
    // `filled` turns a point into a circle, an explicit stroke outlines filled symbols.
    let filled = parse_both(&encoded("point", r#","filled":true"#, ""));
    assert_eq!(filled.series[0].fill[0].a, 0.7);
    assert_eq!(filled.series[0].stroke_width, 0.0);
    let outlined = parse_both(&encoded("circle", r#","stroke":"red""#, ""));
    assert_eq!(outlined.series[0].stroke, vec![with_alpha(RED, 0.7)]);
    assert_eq!(outlined.series[0].stroke_width, 2.0);
    // A width alone draws no outline on a filled symbol.
    let width_only = parse_both(&encoded("circle", r#","strokeWidth":3"#, ""));
    assert_eq!(width_only.series[0].stroke_width, 0.0);
    // A mark opacity of either kind replaces the default; an encoded fillOpacity scales it.
    for (props, channels, alpha) in [
        (r#","opacity":1"#, "", 1.0),
        (r#","fillOpacity":0.5"#, "", 0.5),
        ("", r#","fillOpacity":{"value":0.5}"#, 0.35),
    ] {
        let parsed = parse_both(&encoded("circle", props, channels));
        assert_eq!(parsed.series[0].fill[0].a, alpha, "{props}{channels}");
    }
}

#[test]
fn aggregated_symbols_are_opaque() {
    let channels = |mark: &str| {
        encoded(mark, "", "").replace(
            r#""y":{"field":"b""#,
            r#""y":{"aggregate":"mean","field":"b""#,
        )
    };
    for mark in ["point", "circle", "square"] {
        let json = channels(mark);
        assert!(json.contains("aggregate"));
        assert_eq!(parse_both(&json).series[0].stroke[0].a, 1.0, "{mark}");
        // Composed views resolve the aggregate before the mark is parsed.
        let layered = format!(r#"{{"layer":[{json}]}}"#);
        let svg = render_chart(&vegalite::parse(&layered, false).unwrap());
        assert!(!svg.contains(r#"opacity="0.7""#), "{mark}: {svg}");
        let faded = format!(r#"{{"layer":[{}]}}"#, encoded(mark, "", ""));
        let svg = render_chart(&vegalite::parse(&faded, false).unwrap());
        assert!(svg.contains(r#"opacity="0.7""#), "{mark}: {svg}");
    }
}

#[test]
fn color_and_fill_color_single_color_marks() {
    for mark in ["bar", "area", "trail", "point", "circle", "square"] {
        // Symbols are faded by default.
        let alpha = default_alpha(mark);
        let parsed = parse_both(&spec(mark, r#","color":"red""#, false));
        for series in &parsed.series {
            if mark == "point" {
                assert!(series.fill.iter().all(|fill| fill.a == 0.0));
            } else {
                assert_eq!(series.fill, vec![with_alpha(RED, alpha)], "{mark}");
            }
            assert_eq!(series.stroke, vec![with_alpha(RED, alpha)], "{mark}");
        }
        // `fill` wins over `color` for the fill.
        let parsed = parse_both(&spec(mark, r#","color":"red","fill":"green""#, false));
        assert!(
            parsed
                .series
                .iter()
                .all(|series| series.fill == vec![with_alpha(GREEN, alpha)]),
            "{mark}"
        );
    }
    let svg = render_chart(&parse_both(&spec("bar", r#","color":"red""#, false)));
    assert!(svg.contains(r##"fill="#ff0000""##));
}

#[test]
fn a_color_field_wins_over_mark_color() {
    let plain = parse_both(&spec("bar", "", true));
    let styled = parse_both(&spec("bar", r#","color":"red","fill":"green""#, true));
    assert_eq!(
        plain
            .series
            .iter()
            .map(|s| s.fill.clone())
            .collect::<Vec<_>>(),
        styled
            .series
            .iter()
            .map(|s| s.fill.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn lines_take_color_stroke_and_width() {
    let parsed = parse_both(&spec(
        "line",
        r#","color":"green","stroke":"red","strokeWidth":4,"strokeOpacity":0.5"#,
        false,
    ));
    let series = &parsed.series[0];
    assert_eq!(series.stroke, vec![with_alpha(RED, 0.5)]);
    assert_eq!(series.fill, vec![with_alpha(RED, 0.5)]);
    assert_eq!(series.stroke_width, 4.0);

    let parsed = parse_both(&spec("line", r#","color":"green""#, false));
    assert_eq!(parsed.series[0].stroke, vec![GREEN]);
}

#[test]
fn opacities_scale_alpha() {
    let parsed = parse_both(&spec(
        "bar",
        r#","color":"red","opacity":0.5,"fillOpacity":0.5"#,
        false,
    ));
    assert_eq!(parsed.series[0].fill, vec![with_alpha(RED, 0.25)]);
    let svg = render_chart(&parsed);
    assert!(svg.contains(r#"fill-opacity="0.25""#));

    // Opacity also applies to palette colors under a color field.
    let parsed = parse_both(&spec("point", r#","opacity":0.5"#, true));
    assert!(
        parsed
            .series
            .iter()
            .all(|series| series.stroke.iter().all(|color| color.a == 0.5))
    );
}

#[test]
fn unfilled_symbols_keep_only_their_outline() {
    let parsed = parse_both(&spec(
        "point",
        r#","filled":false,"color":"red","strokeWidth":2"#,
        false,
    ));
    let series = &parsed.series[0];
    assert!(series.fill.iter().all(|color| color.a == 0.0));
    assert_eq!(series.stroke, vec![with_alpha(RED, 0.7)]);
    assert_eq!(series.stroke_width, 2.0);

    // `filled: false` only moves `color` to the stroke: an explicit fill still draws.
    for (mark_props, channels) in [
        (r#","filled":false,"fill":"red""#, ""),
        (r#","filled":false"#, r#","fill":{"value":"red"}"#),
    ] {
        let parsed = parse_both(&encoded("circle", mark_props, channels));
        assert_eq!(
            parsed.series[0].fill,
            vec![with_alpha(RED, 0.7)],
            "{mark_props}{channels}"
        );
    }

    // On hollow symbols a color field owns the stroke, as on lines.
    let plain = parse_both(&encoded(
        "circle",
        r#","filled":false"#,
        r#","color":{"field":"c","type":"nominal"}"#,
    ));
    let stroked = parse_both(&encoded(
        "circle",
        r#","filled":false,"stroke":"red""#,
        r#","color":{"field":"c","type":"nominal"}"#,
    ));
    let strokes = |spec: &ChartSpec| {
        spec.series
            .iter()
            .map(|series| series.stroke.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(strokes(&plain), strokes(&stroked));
    assert_ne!(strokes(&plain)[0], strokes(&plain)[1]);
}

#[test]
fn tooltip_is_ignored() {
    let plain = parse_both(&spec("bar", "", false));
    let tooltip = parse_both(&spec("bar", r#","tooltip":true"#, false));
    assert_eq!(plain, tooltip);
}

#[test]
fn layered_views_take_mark_styles() {
    let json = format!(
        r#"{{"data":{DATA},"layer":[{{"mark":{{"type":"bar","color":"red"}},
            "encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}}}}}}]}}"#
    );
    let svg = render_chart(&parse_both(&json));
    assert!(svg.contains(r##"fill="#ff0000""##), "{svg}");
}

#[test]
fn invalid_style_values_are_rejected_in_both_modes() {
    for (props, message) in [
        (r#","color":"nope""#, "mark.color must be a valid color"),
        (r#","fill":3"#, "mark.fill must be a valid color"),
        (
            r#","opacity":1.5"#,
            "mark.opacity must be a number from 0 to 1",
        ),
        (
            r#","fillOpacity":-0.1"#,
            "mark.fillOpacity must be a number from 0 to 1",
        ),
    ] {
        let json = spec("bar", props, false);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert_eq!(error, message, "{json}");
        }
    }
    for (props, message) in [
        (
            r#","strokeWidth":-1"#,
            "mark.strokeWidth must be a number from 0 to 100",
        ),
        (r#","filled":"no""#, "mark.filled must be a boolean"),
    ] {
        let json = spec("point", props, false);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert_eq!(error, message, "{json}");
        }
    }
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    let point = &schema["$defs"]["MarkPointObject"]["properties"];
    for key in ["opacity", "fillOpacity", "strokeOpacity"] {
        assert_eq!(point[key]["minimum"], 0.0, "{key}");
        assert_eq!(point[key]["maximum"], 1.0, "{key}");
    }
    assert_eq!(point["strokeWidth"]["maximum"], 100.0);
}

#[test]
fn strict_mode_rejects_mark_properties_it_does_not_draw() {
    for (mark, props, key) in [
        ("bar", r#","cornerRadius":3"#, "mark.cornerRadius"),
        ("bar", r#","stroke":"red""#, "mark.stroke"),
        ("area", r#","strokeWidth":2"#, "mark.strokeWidth"),
        ("point", r#","angle":45"#, "mark.angle"),
        ("circle", r#","size":40"#, "mark.size"),
        ("line", r#","fill":"red""#, "mark.fill"),
    ] {
        let json = spec(mark, props, false);
        let error = vegalite::parse(&json, true).expect_err(&json);
        assert!(error.contains(key), "{json}: {error}");
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "typed schema must also reject {json}"
        );
        // Lenient mode keeps ignoring them.
        vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    }
    let json = format!(
        r#"{{"mark":{{"type":"rect","cornerRadius":2}},"data":{DATA},
                "encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"c","type":"nominal"}},"color":{{"field":"b","type":"quantitative"}}}}}}"#
    );
    let error = vegalite::parse(&json, true).expect_err(&json);
    assert!(error.contains("mark.cornerRadius"), "{json}: {error}");
    let json = format!(
        r#"{{"mark":{{"type":"arc","thetaOffset":2}},"data":{DATA},
                "encoding":{{"theta":{{"field":"b","type":"quantitative"}},"color":{{"field":"a","type":"nominal"}}}}}}"#
    );
    let error = vegalite::parse(&json, true).expect_err(&json);
    assert!(error.contains("mark.thetaOffset"), "{json}: {error}");
}

/// Like [`spec`], with a string mark and extra encoding channels.
fn encoded(mark: &str, mark_props: &str, channels: &str) -> String {
    let x = if matches!(mark, "point" | "circle" | "square") {
        r#"{"field":"b","type":"quantitative"}"#
    } else {
        r#"{"field":"a","type":"nominal"}"#
    };
    format!(
        r#"{{"width":300,"height":200,"mark":{{"type":"{mark}"{mark_props}}},"data":{DATA},
            "encoding":{{"x":{x},"y":{{"field":"b","type":"quantitative"}}{channels}}}}}"#
    )
}

#[test]
fn constant_encoding_values_style_the_mark() {
    for mark in ["bar", "area", "trail", "point", "circle", "square"] {
        let parsed = parse_both(&encoded(mark, "", r#","color":{"value":"red"}"#));
        for series in &parsed.series {
            // `color` drives the outline of hollow points.
            let channel = if mark == "point" {
                &series.stroke
            } else {
                &series.fill
            };
            assert_eq!(
                channel,
                &vec![with_alpha(RED, default_alpha(mark))],
                "{mark}"
            );
        }
        let parsed = parse_both(&encoded(
            mark,
            "",
            r#","fill":{"value":"green"},"opacity":{"value":0.5}"#,
        ));
        for series in &parsed.series {
            assert_eq!(series.fill, vec![with_alpha(GREEN, 0.5)], "{mark}");
        }
    }
    let parsed = parse_both(&encoded(
        "line",
        "",
        r#","color":{"value":"red"},"strokeWidth":{"value":5},"strokeOpacity":{"value":0.5}"#,
    ));
    assert_eq!(parsed.series[0].stroke, vec![with_alpha(RED, 0.5)]);
    assert_eq!(parsed.series[0].stroke_width, 5.0);

    // A bare string mark takes encoding values too.
    let json =
        encoded("bar", "", r#","color":{"value":"red"}"#).replace(r#"{"type":"bar"}"#, r#""bar""#);
    assert!(json.contains(r#""mark":"bar""#));
    assert_eq!(parse_both(&json).series[0].fill, vec![RED]);
}

#[test]
fn encoding_values_win_over_mark_properties() {
    // Vega-Lite: an encoding `color` value replaces the mark's fill on filled marks ...
    let parsed = parse_both(&encoded(
        "bar",
        r#","fill":"green","opacity":0.2"#,
        r#","color":{"value":"red"},"opacity":{"value":1}"#,
    ));
    assert_eq!(parsed.series[0].fill, vec![RED]);
    // ... and the stroke of lines, while an encoding `fill` beats an encoding `color`.
    let parsed = parse_both(&encoded(
        "line",
        r#","stroke":"green""#,
        r#","color":{"value":"red"}"#,
    ));
    assert_eq!(parsed.series[0].stroke, vec![RED]);
    let parsed = parse_both(&encoded(
        "point",
        "",
        r#","color":{"value":"red"},"fill":{"value":"green"}"#,
    ));
    // A hollow point takes the color for its outline and the fill inside.
    assert_eq!(parsed.series[0].fill, vec![with_alpha(GREEN, 0.7)]);
    assert_eq!(parsed.series[0].stroke, vec![with_alpha(RED, 0.7)]);
    let parsed = parse_both(&encoded(
        "circle",
        "",
        r#","color":{"value":"red"},"fill":{"value":"green"}"#,
    ));
    assert_eq!(parsed.series[0].fill, vec![with_alpha(GREEN, 0.7)]);
    // Vega-Lite drops the whole color encoding then, so red is not used for the outline.
    assert_ne!(parsed.series[0].stroke, vec![with_alpha(RED, 0.7)]);
}

#[test]
fn layered_views_inherit_encoding_values() {
    let json = format!(
        r#"{{"data":{DATA},"encoding":{{"x":{{"field":"a","type":"nominal"}},
            "y":{{"field":"b","type":"quantitative"}},"color":{{"value":"red"}}}},
            "layer":[{{"mark":"bar"}}]}}"#
    );
    let svg = render_chart(&parse_both(&json));
    assert!(svg.contains(r##"fill="#ff0000""##), "{svg}");
}

#[test]
fn invalid_encoding_values_are_rejected_in_both_modes() {
    for (channels, message) in [
        (
            r#","color":{"value":"nope"}"#,
            "encoding.color.value must be a valid color",
        ),
        (
            r#","opacity":{"value":2}"#,
            "encoding.opacity.value must be a number from 0 to 1",
        ),
        (
            r#","color":{"value":null}"#,
            "encoding.color.value must not be null",
        ),
    ] {
        let json = encoded("bar", "", channels);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert_eq!(error, message, "{json}");
        }
    }
    let json = encoded("line", "", r#","strokeWidth":{"value":101}"#);
    assert_eq!(
        vegalite::parse(&json, true).expect_err(&json),
        "encoding.strokeWidth.value must be a number from 0 to 100"
    );
    // Channels a mark does not draw stay unsupported in strict mode.
    let json = encoded("bar", "", r#","strokeWidth":{"value":2}"#);
    assert_eq!(
        vegalite::parse(&json, true).expect_err(&json),
        "unknown key: encoding.strokeWidth"
    );
    assert!(serde_json::from_str::<VegaLiteSpec>(&json).is_err());
}

#[test]
fn the_json_schema_bounds_encoding_values() {
    let schema = serde_json::to_value(schemars::schema_for!(VegaLiteSpec)).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(defs["VlUnitValueDef"]["properties"]["value"]["maximum"], 1);
    assert_eq!(
        defs["VlStrokeWidthValueDef"]["properties"]["value"]["maximum"],
        100
    );
    assert_eq!(
        defs["VlColorValueDef"]["properties"]["value"]["type"],
        "string"
    );
}

#[test]
fn encoding_fill_and_stroke_win_over_a_color_field() {
    // Vega-Lite drops the color encoding then: one red series, no legend.
    let parsed = parse_both(&encoded(
        "circle",
        "",
        r#","color":{"field":"c","type":"nominal"},"fill":{"value":"red"}"#,
    ));
    assert_eq!(parsed.series.len(), 1);
    assert_eq!(parsed.series[0].fill, vec![with_alpha(RED, 0.7)]);
    // Sparse color categories no longer matter once the color field is dropped.
    let sparse = parse_both(
        r#"{"mark":"line","data":{"values":[{"a":"A","b":1,"c":"x"},{"a":"B","b":2,"c":"y"}]},
            "encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"},
            "color":{"field":"c","type":"nominal"},"stroke":{"value":"red"}}}"#,
    );
    assert_eq!(sparse.series.len(), 1);
    assert_eq!(sparse.series[0].stroke, vec![RED]);

    // A mark `stroke` does not beat a line's color field, an encoding `stroke` does.
    // Color-split lines need every category at every x.
    let line = |mark_props: &str, channels: &str| {
        parse_both(&format!(
            r#"{{"mark":{{"type":"line"{mark_props}}},"data":{{"values":[
                {{"a":"A","b":1,"c":"x"}},{{"a":"B","b":2,"c":"x"}},
                {{"a":"A","b":3,"c":"y"}},{{"a":"B","b":4,"c":"y"}}]}},
                "encoding":{{"x":{{"field":"a","type":"nominal"}},
                "y":{{"field":"b","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal"}}{channels}}}}}"#
        ))
    };
    let plain = line("", "");
    let marked = line(r#","stroke":"red""#, "");
    assert_eq!(
        plain
            .series
            .iter()
            .map(|s| s.stroke.clone())
            .collect::<Vec<_>>(),
        marked
            .series
            .iter()
            .map(|s| s.stroke.clone())
            .collect::<Vec<_>>()
    );
    let encoded_stroke = line("", r#","stroke":{"value":"red"}"#);
    assert_eq!(encoded_stroke.series.len(), 1);
    assert_eq!(encoded_stroke.series[0].stroke, vec![RED]);
}

#[test]
fn hollow_symbol_legends_keep_visible_swatches() {
    let json = encoded(
        "circle",
        r#","filled":false"#,
        r#","color":{"field":"c","type":"nominal"}"#,
    );
    let parsed = parse_both(&json);
    let svg = render_chart(&parsed);
    for series in &parsed.series {
        let stroke = series.stroke[0];
        let hex = format!("#{:02x}{:02x}{:02x}", stroke.r, stroke.g, stroke.b);
        // The legend swatch is filled with the outline color, faded like the symbol.
        assert!(
            svg.contains(&format!(
                r#"width="12" height="12" fill="{hex}" fill-opacity="0.7"/>"#
            )),
            "{hex} swatch missing: {svg}"
        );
    }
}

#[test]
fn an_overridden_color_field_leaves_no_legend_or_grouping() {
    // Dropped before the legend is read: no color legend for the bar.
    let json = encoded(
        "bar",
        "",
        r#","color":{"field":"c","type":"nominal"},"fill":{"value":"red"}"#,
    );
    let plain = parse_both(&encoded("bar", "", r#","fill":{"value":"red"}"#));
    assert_eq!(parse_both(&json), plain);

    // ... and before a layered view aggregates: the mean is over both records.
    let layered = |fill: &str| {
        format!(
            r#"{{"data":{{"values":[{{"a":"A","b":2,"c":"x"}},{{"a":"A","b":4,"c":"y"}}]}},
                "layer":[{{"mark":"bar","encoding":{{"x":{{"field":"a","type":"nominal"}},
                "y":{{"field":"b","type":"quantitative","aggregate":"mean"}},
                "color":{{"field":"c","type":"nominal"}}{fill}}}}}]}}"#
        )
    };
    let parsed = format!("{:?}", parse_both(&layered(r#","fill":{"value":"red"}"#)));
    assert!(parsed.contains("values: [3.0]"), "{parsed}");
    assert!(!parsed.contains("values: [6.0]"), "{parsed}");
}

#[test]
fn explicit_null_fill_and_stroke_ignore_the_mark_color() {
    // Vega-Lite: `fill: null` makes the fill fall back to the default color, not `color`.
    let plain = parse_both(&encoded("circle", "", ""));
    let parsed = parse_both(&encoded(
        "circle",
        r#","color":"red","fill":null,"stroke":"black""#,
        "",
    ));
    assert_eq!(parsed.series[0].fill, plain.series[0].fill);
    assert_ne!(parsed.series[0].fill, vec![RED]);
    let line_plain = parse_both(&encoded("line", "", ""));
    let line = parse_both(&encoded("line", r#","color":"red","stroke":null"#, ""));
    assert_eq!(line.series[0].stroke, line_plain.series[0].stroke);
}

#[test]
fn composed_views_accept_a_legend_on_an_overridden_color() {
    let json = format!(
        r#"{{"data":{DATA},"layer":[{{"mark":"bar","encoding":{{
            "x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal","legend":null}},"fill":{{"value":"red"}}}}}}]}}"#
    );
    let svg = render_chart(&parse_both(&json));
    assert!(svg.contains(r##"fill="#ff0000""##), "{svg}");
}

#[test]
fn inherited_color_legends_are_checked_on_each_resolved_leaf() {
    let layered = |fill: &str| {
        format!(
            r#"{{"data":{DATA},"encoding":{{
                "x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}},
                "color":{{"field":"c","type":"nominal","legend":null}}}},
                "layer":[{{"mark":"bar"{fill}}}]}}"#
        )
    };
    let json = layered(r#","encoding":{"fill":{"value":"red"}}"#);
    let svg = render_chart(&parse_both(&json));
    assert!(svg.contains(r##"fill="#ff0000""##), "{svg}");

    let json = layered("");
    for strict in [false, true] {
        let error = vegalite::parse(&json, strict).expect_err(&json);
        assert!(
            error.to_string().contains(
                "encoding.color.legend is not supported in layered or concatenated views yet"
            ),
            "{error}"
        );
    }
}

#[test]
fn an_encoding_color_value_beats_a_null_mark_channel() {
    let bar = parse_both(&encoded(
        "bar",
        r#","fill":null"#,
        r#","color":{"value":"red"}"#,
    ));
    assert_eq!(bar.series[0].fill, vec![RED]);
    let line = parse_both(&encoded(
        "line",
        r#","stroke":null"#,
        r#","color":{"value":"red"}"#,
    ));
    assert_eq!(line.series[0].stroke, vec![RED]);
}

#[test]
fn the_typed_schema_keeps_an_explicit_null_fill_or_stroke() {
    for (mark, props) in [
        ("bar", r#","fill":null"#),
        ("line", r#","stroke":null"#),
        ("point", r#","fill":null,"stroke":null"#),
    ] {
        let json = encoded(mark, props, "");
        let typed: VegaLiteSpec = serde_json::from_str(&json).expect(&json);
        let round_trip = serde_json::to_value(&typed).unwrap();
        let original: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(round_trip["mark"], original["mark"], "{json}");
    }
}

#[test]
fn a_child_color_legend_is_dropped_by_an_inherited_fill_value() {
    let json = format!(
        r#"{{"data":{DATA},"encoding":{{
            "x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}},
            "fill":{{"value":"red"}}}},
            "layer":[{{"mark":"bar","encoding":{{
                "color":{{"field":"c","type":"nominal","legend":null}}}}}}]}}"#
    );
    let svg = render_chart(&parse_both(&json));
    assert!(svg.contains(r##"fill="#ff0000""##), "{svg}");
}
