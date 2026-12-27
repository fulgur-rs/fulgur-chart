//! Vega-Lite `encoding.<x|y>.axis` on position channels.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;

const DATA: &str =
    r#"{"values":[{"a":"A","b":28},{"a":"B","b":55},{"a":"C","b":43},{"a":"D","b":91}]}"#;

fn spec(mark: &str, encoding: &str) -> String {
    format!(r#"{{"width":300,"height":200,"mark":"{mark}","data":{DATA},"encoding":{encoding}}}"#)
}

fn parse_both(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    assert_eq!(lenient, strict);
    strict
}

fn svg(json: &str) -> String {
    fulgur_chart::render::render_chart(&parse_both(json))
}

#[test]
fn titles_can_be_set_styled_or_removed() {
    let chart = parse_both(&spec(
        "bar",
        r##"{"x":{"field":"a","type":"nominal","axis":{"title":"Letter","titleColor":"#336699","titleFontSize":15}},
            "y":{"field":"b","type":"quantitative","axis":{"title":null}}}"##,
    ));
    let title = chart.x_axis.title.expect("x title");
    assert_eq!(title.text, "Letter");
    assert_eq!(title.font_size, Some(15.0));
    assert!(title.color.is_some());
    assert!(chart.y_axis.title.is_none());

    // A temporal line has default titles; axis.title replaces or removes them.
    let json = r#"{"mark":"line","data":{"values":[{"t":"2024-01-01","v":1},{"t":"2024-02-01","v":3}]},
        "encoding":{"x":{"field":"t","type":"temporal","axis":{"title":"Day"}},
                    "y":{"field":"v","type":"quantitative","axis":{"title":null}}}}"#;
    let chart = parse_both(json);
    assert_eq!(
        chart.x_axis.title.map(|title| title.text).as_deref(),
        Some("Day")
    );
    assert!(chart.y_axis.title.is_none());
}

#[test]
fn grid_and_domain_lines_can_be_turned_off_or_on() {
    let chart = parse_both(&spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal","axis":{"grid":true,"domain":false}},
            "y":{"field":"b","type":"quantitative","axis":{"grid":false}}}"#,
    ));
    assert!(chart.x_axis.grid.display);
    assert!(!chart.x_axis.border.display);
    assert!(!chart.y_axis.grid.display);
}

#[test]
fn number_formats_label_quantitative_ticks() {
    let json = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","axis":{"format":"$.2f","formatType":"number"}}}"#,
    );
    parse_both(&json);
    let out = svg(&json);
    assert!(out.contains(">$20.00<"), "{out}");
    assert!(out.contains(">$100.00<"), "{out}");

    // Horizontal bars format their x axis; points format both.
    let horizontal = svg(&spec(
        "bar",
        r#"{"y":{"field":"a","type":"nominal"},"x":{"field":"b","type":"quantitative","axis":{"format":"~s"}}}"#,
    ));
    assert!(horizontal.contains(">100<"), "{horizontal}");
    let points = svg(&spec(
        "point",
        r#"{"x":{"field":"b","type":"quantitative","axis":{"format":".0%"}},"y":{"field":"b","type":"quantitative","axis":{"format":"+d"}}}"#,
    ));
    assert!(
        points.contains(">4000%<") || points.contains(">10000%<"),
        "{points}"
    );
    assert!(points.contains(">+20<"), "{points}");
}

#[test]
fn unsupported_axes_are_rejected_in_both_modes() {
    for (mark, encoding) in [
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal","axis":null},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal","axis":{"labelAngle":45}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        // Formats only apply to quantitative linear axes yet.
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal","axis":{"format":"d"}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","axis":{"format":"%Y"}}}"#,
        ),
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","axis":{"formatType":"time"}}}"#,
        ),
        // Lines the layouts cannot draw yet.
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","axis":{"domain":true}}}"#,
        ),
        (
            "line",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","axis":{"domain":true}}}"#,
        ),
        (
            "bar",
            r#"{"y":{"field":"a","type":"nominal","axis":{"grid":true}},"x":{"field":"b","type":"quantitative"}}"#,
        ),
    ] {
        let json = spec(mark, encoding);
        assert!(vegalite::parse(&json, false).is_err(), "{encoding}");
        assert!(vegalite::parse(&json, true).is_err(), "{encoding}");
    }
    for kind in ["nominal", "ordinal", "temporal"] {
        let json = spec(
            "point",
            &format!(
                r#"{{"x":{{"field":"b","type":"{kind}","axis":{{"format":"d"}}}},"y":{{"field":"b","type":"quantitative"}}}}"#
            ),
        );
        assert!(vegalite::parse(&json, false).is_err(), "{kind}");
        assert!(vegalite::parse(&json, true).is_err(), "{kind}");
    }
    let temporal = r#"{"mark":"line","data":{"values":[{"t":"2024-01-01","v":1}]},
        "encoding":{"x":{"field":"t","type":"temporal","axis":{"format":"%b"}},"y":{"field":"v","type":"quantitative"}}}"#;
    assert!(vegalite::parse(temporal, false).is_err());
    let layered = format!(
        r#"{{"data":{DATA},"layer":[{{"mark":"bar","encoding":{{"x":{{"field":"a","type":"nominal","axis":{{"title":"A"}}}},"y":{{"field":"b","type":"quantitative"}}}}}}]}}"#
    );
    assert!(vegalite::parse(&layered, false).is_err());
}

#[test]
fn typed_schema_accepts_position_axes() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    let axis = r##"{"title":"T","titleColor":"#123456","titleFontSize":12,"grid":false,"domain":true,"format":",.1f","formatType":"number"}"##;
    for (mark, encoding) in [
        (
            "bar",
            format!(
                r#"{{"x":{{"field":"a","type":"nominal","axis":{{"title":null}}}},"y":{{"field":"b","type":"quantitative","axis":{axis}}}}}"#
            ),
        ),
        (
            "bar",
            format!(
                r#"{{"y":{{"field":"a","type":"nominal","axis":{{"grid":true}}}},"x":{{"aggregate":"count","axis":{axis}}}}}"#
            ),
        ),
        (
            "line",
            format!(
                r#"{{"x":{{"field":"a","type":"nominal","axis":{{"title":"A"}}}},"y":{{"field":"b","axis":{axis}}}}}"#
            ),
        ),
        (
            "line",
            format!(
                r#"{{"x":{{"field":"a","type":"temporal","axis":{{"title":"A"}}}},"y":{{"field":"b","type":"quantitative","axis":{axis}}}}}"#
            ),
        ),
        (
            "area",
            format!(
                r#"{{"x":{{"field":"a","type":"ordinal","axis":{{"domain":false}}}},"y":{{"field":"b","axis":{axis}}}}}"#
            ),
        ),
        (
            "trail",
            format!(
                r#"{{"x":{{"field":"a","type":"nominal","axis":{{"domain":false}}}},"y":{{"field":"b","type":"quantitative","axis":{axis}}}}}"#
            ),
        ),
        (
            "point",
            format!(
                r#"{{"x":{{"field":"b","type":"quantitative","axis":{axis}}},"y":{{"field":"b","type":"quantitative","axis":{axis}}}}}"#
            ),
        ),
        (
            "circle",
            format!(
                r#"{{"x":{{"field":"b","type":"quantitative","axis":{axis}}},"y":{{"field":"b","type":"quantitative","axis":{axis}}}}}"#
            ),
        ),
        (
            "line",
            format!(
                r#"{{"x":{{"field":"a","type":"nominal"}},"y":{{"aggregate":"count","axis":{axis}}}}}"#
            ),
        ),
        (
            "circle",
            format!(
                r#"{{"x":{{"field":"b","type":"quantitative"}},"y":{{"aggregate":"count","axis":{axis}}}}}"#
            ),
        ),
        (
            "square",
            format!(
                r#"{{"x":{{"field":"b","type":"quantitative","axis":{axis}}},"y":{{"field":"b","type":"quantitative","axis":{axis}}}}}"#
            ),
        ),
    ] {
        let json = format!(r#"{{"mark":"{mark}","data":{DATA},"encoding":{encoding}}}"#);
        let typed: VegaLiteSpec = serde_json::from_str(&json)
            .unwrap_or_else(|error| panic!("{mark} {encoding}: {error}"));
        let expected: serde_json::Value = serde_json::from_str(&encoding).unwrap();
        assert_eq!(
            serde_json::to_value(&typed).unwrap()["encoding"],
            expected,
            "{mark}"
        );
    }
    for bad in [
        r#"{"labelAngle":45}"#,
        r#"{"formatType":"time"}"#,
        r#"{"grid":1}"#,
    ] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{"x":{{"field":"a"}},"y":{{"field":"b","axis":{bad}}}}}}}"#
        );
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn axis_options_change_the_drawing() {
    let base =
        r#"{"x":{"field":"a","type":"nominal"XAXIS},"y":{"field":"b","type":"quantitative"YAXIS}}"#;
    let render =
        |x: &str, y: &str| svg(&spec("bar", &base.replace("XAXIS", x).replace("YAXIS", y)));
    let plain = render("", "");
    for (x, y) in [
        (r#","axis":{"domain":false}"#, ""),
        ("", r#","axis":{"grid":false}"#),
        ("", r#","axis":{"title":"Count"}"#),
        (r#","axis":{"title":"Letter","titleFontSize":20}"#, ""),
    ] {
        assert_ne!(render(x, y), plain, "{x}{y}");
    }
    assert!(render("", r#","axis":{"title":"Count"}"#).contains(">Count<"));
}

#[test]
fn large_x_titles_stay_inside_the_canvas() {
    for (mark, encoding) in [
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal","axis":{"title":"Revenue","titleFontSize":60}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "bar",
            r#"{"y":{"field":"a","type":"nominal"},"x":{"field":"b","type":"quantitative","axis":{"title":"Revenue","titleFontSize":60}}}"#,
        ),
        (
            "point",
            r#"{"x":{"field":"b","type":"quantitative","axis":{"title":"Revenue","titleFontSize":60}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
    ] {
        // Also on a short canvas, where the title band has to shrink.
        for height in [200, 100] {
            // A canvas size (the CLI's --width / --height), not a Vega-Lite view size.
            let mut chart = parse_both(&spec(mark, encoding));
            fulgur_chart::layout::override_output_size(
                &mut chart,
                Some(300.0),
                Some(f64::from(height)),
            );
            let out = fulgur_chart::render::render_chart(&chart);
            let end = out.find(">Revenue<").expect("x title");
            let start = out[..end].rfind("<text").expect("text element");
            let element = &out[start..end];
            let y: f64 = element
                .split(" y=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .and_then(|value| value.parse().ok())
                .unwrap_or_else(|| panic!("{element}"));
            // The baseline plus the descenders of a 60px font fit in the canvas.
            assert!(
                y + 60.0 * 0.25 <= f64::from(height),
                "{mark} {height}: baseline {y}"
            );
        }
    }
}

#[test]
fn review_edge_cases() {
    use fulgur_chart::font::DEFAULT_FONT;
    use fulgur_chart::text::TextMeasurer;
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();

    // Ranged and binned bars (histograms) have no axis options yet: say so.
    let histogram = r#"{"mark":"bar","data":{"values":[{"v":1},{"v":2},{"v":7}]},
        "encoding":{"x":{"field":"v","bin":true},"y":{"aggregate":"count","axis":{"format":",d"}}}}"#;
    for strict in [false, true] {
        assert_eq!(
            vegalite::parse(histogram, strict).unwrap_err(),
            "encoding.y.axis is not supported on ranged or binned marks yet"
        );
    }

    // Title styling needs a title where the chart has no default one yet.
    let untitled = spec(
        "point",
        r##"{"x":{"field":"b","type":"quantitative","axis":{"titleColor":"#336699"}},"y":{"field":"b","type":"quantitative"}}"##,
    );
    for strict in [false, true] {
        assert!(
            vegalite::parse(&untitled, strict)
                .unwrap_err()
                .contains("need an axis.title")
        );
    }
    // The temporal line's default title can be styled alone.
    let temporal = r#"{"mark":"line","data":{"values":[{"t":"2024-01-01","v":1},{"t":"2024-02-01","v":3}]},
        "encoding":{"x":{"field":"t","type":"temporal","axis":{"titleFontSize":15}},"y":{"field":"v","type":"quantitative"}}}"#;
    assert_eq!(
        parse_both(temporal).x_axis.title.unwrap().font_size,
        Some(15.0)
    );

    // A wide formatted label at the right end of a scatter x axis stays in the canvas.
    let wide = spec(
        "point",
        r#"{"x":{"field":"b","type":"quantitative","axis":{"format":"*<20.2f"}},"y":{"field":"b","type":"quantitative"}}"#,
    );
    let chart = parse_both(&wide);
    let layout = fulgur_chart::layout::scatter::compute_scatter_layout(&chart, &measurer);
    let last = chart
        .x_axis
        .ticks
        .format
        .as_ref()
        .unwrap()
        .d3
        .as_ref()
        .unwrap()
        .format(*layout.x_ticks.ticks.last().unwrap());
    let half = f64::from(measurer.width(&last, chart.theme.font_size as f32)) / 2.0;
    assert!(
        layout.xs.map(*layout.x_ticks.ticks.last().unwrap()) + half <= chart.width + 1e-9,
        "label {last:?} overflows"
    );
    // So does a wide label at the left end.
    let wide_first = spec(
        "point",
        r#"{"x":{"field":"b","type":"quantitative","axis":{"format":".20f"}},"y":{"field":"b","type":"quantitative"}}"#,
    );
    let chart = parse_both(&wide_first);
    let layout = fulgur_chart::layout::scatter::compute_scatter_layout(&chart, &measurer);
    let first_tick = layout.x_ticks.ticks[0];
    let first = chart
        .x_axis
        .ticks
        .format
        .as_ref()
        .unwrap()
        .d3
        .as_ref()
        .unwrap()
        .format(first_tick);
    let half = f64::from(measurer.width(&first, chart.theme.font_size as f32)) / 2.0;
    assert!(
        layout.xs.map(first_tick) - half >= -1e-9,
        "label {first:?} overflows"
    );
    // On a narrow canvas those labels shrink their room instead of the plot width.
    let narrow = wide_first.replace(r#""width":300"#, r#""width":120"#);
    let chart = parse_both(&narrow);
    let layout = fulgur_chart::layout::scatter::compute_scatter_layout(&chart, &measurer);
    let (left, right) = (
        layout.xs.map(layout.x_ticks.ticks[0]),
        layout.xs.map(*layout.x_ticks.ticks.last().unwrap()),
    );
    assert!(right - left >= 1.0, "plot width {left}..{right}");
    // So do very wide y labels: the plot stays on the canvas with a positive width.
    for (width, format) in [(300, "050.2f"), (120, ".20f")] {
        let wide_y = spec(
            "point",
            &format!(
                r#"{{"x":{{"field":"b","type":"quantitative"}},"y":{{"field":"b","type":"quantitative","axis":{{"format":"{format}"}}}}}}"#
            ),
        )
        .replace(r#""width":300"#, &format!(r#""width":{width}"#));
        let chart = parse_both(&wide_y);
        let layout = fulgur_chart::layout::scatter::compute_scatter_layout(&chart, &measurer);
        let left = layout.xs.map(layout.x_ticks.ticks[0]);
        let right = layout.xs.map(*layout.x_ticks.ticks.last().unwrap());
        assert!(
            right - left >= 1.0 && right <= chart.width,
            "{format}: plot {left}..{right}"
        );
        // The vertical line frame with an empty first category and a wide last one.
        let line = format!(
            r#"{{"width":120,"height":200,"mark":"line","data":{{"values":[{{"a":"","b":1}},{{"a":"BBBBBBBBBBBBBBBBBBBBBBBB","b":2}}]}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","axis":{{"format":"{format}"}}}}}}}}"#
        );
        let chart = parse_both(&line);
        let frame = fulgur_chart::layout::common::compute(&chart, &measurer);
        assert!(
            frame.plot_right - frame.plot_left >= 1.0 - 1e-9,
            "line {format}: plot {}..{}",
            frame.plot_left,
            frame.plot_right
        );
        // The vertical bar frame too.
        let bar = wide_y
            .replace(r#""mark":"point""#, r#""mark":"bar""#)
            .replace(
                r#"{"x":{"field":"b","type":"quantitative"}"#,
                r#"{"x":{"field":"a","type":"nominal"}"#,
            );
        let chart = parse_both(&bar);
        let frame = fulgur_chart::layout::common::compute(&chart, &measurer);
        assert!(
            frame.plot_right - frame.plot_left >= 1.0 && frame.plot_right <= chart.width,
            "bar {format}: plot {}..{}",
            frame.plot_left,
            frame.plot_right
        );
    }

    // A title band larger than the canvas does not collapse the plot area.
    for (mark, encoding) in [
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal","axis":{"title":"T","titleFontSize":160}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "point",
            r#"{"x":{"field":"b","type":"quantitative","axis":{"title":"T","titleFontSize":160}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "bar",
            r#"{"y":{"field":"a","type":"nominal"},"x":{"field":"b","type":"quantitative","axis":{"title":"T","titleFontSize":160}}}"#,
        ),
    ] {
        let chart = parse_both(&spec(mark, encoding));
        // Rendering must not panic, and the vertical frames keep a positive height (the
        // horizontal bar path is covered by a unit test in the layout module).
        let _ = fulgur_chart::render::render_chart(&chart);
        match chart.kind {
            fulgur_chart::ir::ChartKind::Scatter => {
                let layout =
                    fulgur_chart::layout::scatter::compute_scatter_layout(&chart, &measurer);
                assert!(layout.plot_bottom - layout.plot_top >= 20.0, "{mark}");
            }
            fulgur_chart::ir::ChartKind::Bar {
                horizontal: false, ..
            } => {
                let frame = fulgur_chart::layout::common::compute(&chart, &measurer);
                assert!(frame.plot_bottom - frame.plot_top >= 20.0, "{mark}");
            }
            _ => {}
        }
    }
}

#[test]
fn typed_schema_rejects_what_the_renderer_rejects() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    for (mark, encoding) in [
        // axis: null
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","axis":null}}"#,
        ),
        (
            "line",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","axis":null}}"#,
        ),
        // Number formats on the discrete x channels of lines (bar and point channels take
        // any type, so the renderer checks those).
        (
            "line",
            r#"{"x":{"field":"a","type":"nominal","axis":{"format":".2f"}},"y":{"field":"b"}}"#,
        ),
        (
            "line",
            r#"{"x":{"field":"a","type":"temporal","axis":{"format":".2f"}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
    ] {
        let json = format!(r#"{{"mark":"{mark}","data":{DATA},"encoding":{encoding}}}"#);
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "{mark} {encoding}"
        );
    }
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../bindings/wasm/src/vegalite-schema.json")).unwrap();
    for name in ["VlPositionAxis", "VlDiscreteAxis"] {
        assert_eq!(
            schema["$defs"][name]["properties"]["titleFontSize"]["exclusiveMinimum"], 0.0,
            "{name}"
        );
        // `null` reads as unset in the renderer, so the schema takes it too.
        assert_eq!(
            schema["$defs"][name]["properties"]["titleFontSize"]["type"],
            serde_json::json!(["number", "null"]),
            "{name}"
        );
    }
    // Bar and point channels take any type, so the schema turns away an axis number
    // format conditionally on an explicit non-quantitative `type`.
    for name in ["VlBarMeasureChannel", "VlPointMeasureChannel"] {
        let def = &schema["$defs"][name];
        assert_eq!(
            def["if"]["properties"]["type"]["not"]["enum"],
            serde_json::json!(["quantitative", null]),
            "{name}"
        );
        assert_eq!(
            def["then"]["properties"]["axis"]["properties"]["format"]["type"], "null",
            "{name}"
        );
    }
    // Binned bars (histograms) take no axis options on either channel.
    let bar = &schema["$defs"]["VlBarEncoding"];
    assert_eq!(bar["if"]["anyOf"].as_array().map(Vec::len), Some(2));
    for channel in ["x", "y"] {
        assert_eq!(
            bar["then"]["properties"][channel]["not"]["required"],
            serde_json::json!(["axis"]),
            "{channel}"
        );
    }
}
