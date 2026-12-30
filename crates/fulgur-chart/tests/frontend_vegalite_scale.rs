//! Vega-Lite `encoding.<x|y>.scale` on quantitative position channels.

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

#[test]
fn bar_domain_fixes_the_value_axis() {
    let chart = parse_both(&spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":{"domain":[0,150]}}}"#,
    ));
    assert_eq!(
        (chart.y_axis.min, chart.y_axis.max),
        (Some(0.0), Some(150.0))
    );
}

#[test]
fn explicit_domains_keep_ticks_on_the_nice_step() {
    let chart = parse_both(&spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":{"domain":[0,150]}}}"#,
    ));
    let svg = fulgur_chart::render::render_chart(&chart);
    assert!(svg.contains(">140<"), "{svg}");
    // Vega-Lite does not label the domain end itself (Chart.js would).
    assert!(!svg.contains(">150<"), "{svg}");
}

#[test]
fn horizontal_bars_scale_their_x_axis() {
    let chart = parse_both(&spec(
        "bar",
        r#"{"y":{"field":"a","type":"nominal"},"x":{"field":"b","type":"quantitative","scale":{"domainMax":200}}}"#,
    ));
    assert_eq!((chart.x_axis.min, chart.x_axis.max), (None, Some(200.0)));
    assert!(chart.x_axis.begin_at_zero);
}

#[test]
fn zero_can_be_turned_off_or_on() {
    let line = parse_both(&spec(
        "line",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":{"zero":false}}}"#,
    ));
    assert!(!line.y_axis.begin_at_zero);
    let point = parse_both(&spec(
        "point",
        r#"{"x":{"field":"b","type":"quantitative","scale":{"zero":true}},"y":{"field":"b","type":"quantitative","scale":{"domainMin":10,"type":"linear"}}}"#,
    ));
    assert!(point.x_axis.begin_at_zero);
    assert_eq!(point.y_axis.min, Some(10.0));
}

#[test]
fn null_scales_are_rejected() {
    // The values would be pixels, without an axis.
    let json = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":null}}"#,
    );
    for strict in [false, true] {
        let error = vegalite::parse(&json, strict).unwrap_err();
        assert!(error.contains("encoding.y.scale null"), "{error}");
    }
}

#[test]
fn unsupported_scales_are_rejected_in_both_modes() {
    let cases = [
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"type":"log"}}}"#,
        ),
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"domain":[10,10]}}}"#,
        ),
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"domainMin":5,"domainMax":1}}}"#,
        ),
        // Discrete axes do not take a position scale yet.
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal","scale":{"zero":false}},"y":{"field":"b"}}"#,
        ),
        spec(
            "line",
            r#"{"x":{"field":"a","type":"nominal","scale":{"domain":[0,1]}},"y":{"field":"b"}}"#,
        ),
        // Composed views say where the scale is.
        format!(
            r#"{{"data":{DATA},"layer":[{{"mark":"bar","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","scale":{{"type":"log"}}}}}}}}]}}"#
        ),
    ];
    for json in cases {
        for strict in [false, true] {
            assert!(
                vegalite::parse(&json, strict).is_err(),
                "strict={strict}: {json}"
            );
        }
    }
}

#[test]
fn temporal_line_x_scales_are_rejected() {
    let json = r#"{"mark":"line","data":{"values":[{"t":"2021-01-01","v":1},{"t":"2021-02-01","v":2}]},
        "encoding":{"x":{"field":"t","type":"temporal","scale":{"domain":[0,1]}},"y":{"field":"v","type":"quantitative"}}}"#;
    for strict in [false, true] {
        assert!(vegalite::parse(json, strict).is_err());
    }
    // A temporal line's quantitative y still takes one.
    let json = r#"{"mark":"line","data":{"values":[{"t":"2021-01-01","v":1},{"t":"2021-02-01","v":2}]},
        "encoding":{"x":{"field":"t","type":"temporal"},"y":{"field":"v","type":"quantitative","scale":{"domain":[0,10]}}}}"#;
    assert_eq!(parse_both(json).y_axis.max, Some(10.0));
}

#[test]
fn typed_schema_accepts_position_scales() {
    use fulgur_chart::schema::vegalite::VegaLiteSpec;
    for (mark, encoding) in [
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":{"domain":[0,150]}}}"#,
        ),
        (
            "bar",
            r#"{"y":{"field":"a","type":"nominal"},"x":{"aggregate":"count","scale":{"domainMax":10}}}"#,
        ),
        (
            "line",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"zero":false,"type":"linear"}}}"#,
        ),
        (
            "area",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"domainMin":0.5,"nice":5,"padding":3}}}"#,
        ),
        (
            "text",
            r#"{"x":{"field":"b","type":"quantitative","scale":{"nice":false,"reverse":true}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "point",
            r#"{"x":{"field":"b","type":"quantitative","scale":{"zero":true}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        // Field-less counts take a scale too.
        (
            "line",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"aggregate":"count","scale":{"domain":[0,10]}}}"#,
        ),
        (
            "trail",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"aggregate":"count","type":"quantitative","scale":{"domainMax":10}}}"#,
        ),
        (
            "circle",
            r#"{"x":{"field":"b","type":"quantitative"},"y":{"aggregate":"count","scale":{"zero":false}}}"#,
        ),
    ] {
        let json = format!(r#"{{"mark":"{mark}","data":{DATA},"encoding":{encoding}}}"#);
        let typed: VegaLiteSpec =
            serde_json::from_str(&json).unwrap_or_else(|error| panic!("{encoding}: {error}"));
        let expected: serde_json::Value = serde_json::from_str(encoding).unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap()["encoding"], expected);
    }
    for scale in [r#"{"reverse":1}"#, r#"{"type":"log"}"#, r#"{"domain":[0]}"#] {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{"x":{{"field":"a"}},"y":{{"field":"b","scale":{scale}}}}}}}"#
        );
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "{scale}"
        );
    }
}

#[test]
fn field_less_counts_take_scales() {
    for (mark, x) in [
        ("line", r#"{"field":"a","type":"nominal"}"#),
        ("trail", r#"{"field":"a","type":"nominal"}"#),
        ("point", r#"{"field":"b","type":"quantitative"}"#),
        ("circle", r#"{"field":"b","type":"quantitative"}"#),
        ("square", r#"{"field":"b","type":"quantitative"}"#),
    ] {
        let chart = parse_both(&spec(
            mark,
            &format!(r#"{{"x":{x},"y":{{"aggregate":"count","scale":{{"domain":[0,10]}}}}}}"#),
        ));
        assert_eq!(chart.y_axis.max, Some(10.0), "{mark}");
    }
}

#[test]
fn point_scales_need_a_quantitative_channel() {
    for kind in ["nominal", "ordinal", "temporal"] {
        let json = spec(
            "point",
            &format!(
                r#"{{"x":{{"field":"b","type":"{kind}","scale":{{"domain":[0,100]}}}},"y":{{"field":"b","type":"quantitative"}}}}"#
            ),
        );
        assert!(vegalite::parse(&json, false).is_err(), "{kind}");
        assert!(vegalite::parse(&json, true).is_err(), "{kind}");
    }
    // An explicit quantitative type is accepted.
    let json = spec(
        "point",
        r#"{"x":{"field":"b","type":"quantitative","scale":{"domain":[0,100]}},"y":{"field":"b"}}"#,
    );
    assert_eq!(parse_both(&json).x_axis.max, Some(100.0));
}

#[test]
fn temporal_line_ticks_follow_the_scale() {
    use fulgur_chart::font::DEFAULT_FONT;
    use fulgur_chart::text::TextMeasurer;
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let line = |scale: &str| {
        let json = format!(
            r#"{{"width":300,"height":200,"mark":"line","data":{{"values":[{{"t":"2024-01-01","v":100}},{{"t":"2024-02-01","v":110}}]}},
            "encoding":{{"x":{{"field":"t","type":"temporal"}},"y":{{"field":"v","type":"quantitative"{scale}}}}}}}"#
        );
        fulgur_chart::layout::common::compute(&parse_both(&json), &measurer).ticks
    };
    // Vega-Lite's default domain starts at zero.
    assert_eq!(line("").min, 0.0);
    let unzeroed = line(r#","scale":{"zero":false}"#);
    assert!(unzeroed.min >= 90.0, "{unzeroed:?}");
    assert!(
        unzeroed.ticks.iter().all(|tick| *tick >= 90.0),
        "{unzeroed:?}"
    );
    let bounded = line(r#","scale":{"domain":[50,150]}"#);
    assert_eq!((bounded.min, bounded.max), (50.0, 150.0), "{bounded:?}");
}

#[test]
fn null_secondary_channels_keep_the_scale() {
    let json = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"x2":null,"y":{"field":"b","type":"quantitative","scale":{"domain":[0,150]}},"y2":null}"#,
    );
    // Strict mode rejects the null `x2` / `y2` keys themselves; lenient mode ignores
    // them and must still apply the scale.
    let lenient = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(lenient.y_axis.max, Some(150.0));
}

#[test]
fn explicit_zero_widens_a_domain() {
    let y = |scale: &str| {
        let chart = parse_both(&spec(
            "bar",
            &format!(
                r#"{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","scale":{scale}}}}}"#
            ),
        ));
        (chart.y_axis.min, chart.y_axis.max)
    };
    assert_eq!(
        y(r#"{"domain":[10,200],"zero":true}"#),
        (Some(0.0), Some(200.0))
    );
    assert_eq!(
        y(r#"{"domain":[-50,-10],"zero":true}"#),
        (Some(-50.0), Some(0.0))
    );
    assert_eq!(y(r#"{"domain":[10,200]}"#), (Some(10.0), Some(200.0)));
    // domainMin / domainMax still win over the widened end.
    assert_eq!(
        y(r#"{"domain":[10,200],"zero":true,"domainMin":5}"#),
        (Some(5.0), Some(200.0))
    );
}

/// The ticks of the y axis, whose labels end left of the view, from top to bottom.
fn y_labels(json: &str) -> Vec<String> {
    use fulgur_chart::scene::{Prim, Scene};
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene: Scene = fulgur_chart::layout::build_scene(&parse_both(json), &measurer);
    fn visit(items: &[Prim], labels: &mut Vec<(f64, String)>) {
        for item in items {
            match item {
                Prim::Group { children, .. } => visit(children, labels),
                Prim::Text {
                    y,
                    content,
                    anchor: fulgur_chart::scene::Anchor::End,
                    ..
                } => labels.push((*y, content.clone())),
                _ => {}
            }
        }
    }
    let mut labels = Vec::new();
    visit(&scene.items, &mut labels);
    labels.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The categories end at the axis too.
    labels
        .into_iter()
        .map(|(_, label)| label)
        .filter(|label| label.parse::<f64>().is_ok())
        .collect()
}

fn bars(scale: &str) -> String {
    spec(
        "bar",
        &format!(
            r#"{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","scale":{scale}}}}}"#
        ),
    )
}

#[test]
fn reversed_scales_run_downwards() {
    let plain = y_labels(&bars("{}"));
    assert_eq!((plain[0].as_str(), plain[5].as_str()), ("100", "0"));
    let mut turned = plain;
    turned.reverse();
    assert_eq!(y_labels(&bars(r#"{"reverse":true}"#)), turned);
    assert_eq!(y_labels(&bars(r#"{"domain":[100,0]}"#)), turned);
    // Turned around twice.
    turned.reverse();
    assert_eq!(
        y_labels(&bars(r#"{"domain":[100,0],"reverse":true}"#)),
        turned
    );
}

#[test]
fn nice_and_padding_widen_the_domain() {
    use fulgur_chart::layout::common::compute;
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let domain = |scale: &str| {
        let ticks = compute(&parse_both(&bars(scale)), &measurer).ticks;
        (ticks.min, ticks.max)
    };
    assert_eq!(domain("{}"), (0.0, 100.0));
    assert_eq!(domain(r#"{"nice":false}"#), (0.0, 91.0));
    assert_eq!(domain(r#"{"domain":[3,97]}"#), (3.0, 97.0));
    assert_eq!(domain(r#"{"domain":[3,97],"nice":true}"#), (0.0, 100.0));
    assert_eq!(domain(r#"{"domain":[3,197],"nice":2}"#), (0.0, 200.0));
    // 20 of the 300 pixels that a view without a layout counts on stay free at both ends.
    let (min, max) = domain(r#"{"domain":[0,80],"padding":20}"#);
    assert!((max - min - 80.0 * 300.0 / 260.0).abs() < 1e-9);
    assert!((max + min - 80.0).abs() < 1e-9);
}

/// The height of the image.
fn height(json: &str) -> f64 {
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    fulgur_chart::layout::build_scene(&parse_both(json), &measurer).height
}

#[test]
fn marks_leave_a_narrow_domain_unless_clipped() {
    let bar = |mark: &str| {
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":{"domain":[0,50]}}}"#,
        )
        .replace(r#""mark":"bar""#, &format!(r#""mark":{mark}"#))
    };
    // The bar of 91 is 164 pixels higher than the view of 200.
    let clipped = height(&bar(r#"{"type":"bar","clip":true}"#));
    let whole = height(&bar(r#""bar""#));
    assert!((whole - clipped - 158.0).abs() <= 6.0, "{whole} {clipped}");
}

#[test]
fn stacked_bars_start_at_zero_outside_of_the_domain() {
    // Vega-Lite stacks bars, so that zero is a part of their data ...
    assert_eq!(y_labels(&bars(r#"{"zero":false}"#)).last().unwrap(), "0");
    // ... but not without `stack`, where they start at the edge.
    let overlay = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","stack":null,"scale":{"zero":false}}}"#,
    );
    assert_eq!(y_labels(&overlay).last().unwrap(), "30");
}

#[test]
fn views_that_share_a_scale_merge_it() {
    let layer = |first: &str, second: &str| {
        let view = |mark: &str, scale: &str| {
            format!(
                r#"{{"mark":"{mark}","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"{scale}}}}}}}"#
            )
        };
        y_labels(&format!(
            r#"{{"width":300,"height":200,"data":{DATA},"layer":[{},{}]}}"#,
            view("point", first),
            view("line", second)
        ))
    };
    let ends = |labels: Vec<String>| (labels.last().unwrap().clone(), labels[0].clone());
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    // The scale of one view is that of both.
    let one = layer(r#","scale":{"domain":[20,60]}"#, "");
    assert_eq!(ends(one), pair("20", "60"));
    // The default `zero` of the first view stays, even so.
    let later = layer("", r#","scale":{"domain":[20,60]}"#);
    assert_eq!(ends(later), pair("0", "60"));
    // Explicit domains are joined, and the first value of another property wins.
    let both = layer(
        r#","scale":{"domain":[20,60],"reverse":true}"#,
        r#","scale":{"domain":[50,80],"reverse":false}"#,
    );
    assert_eq!(ends(both), pair("80", "20"));
    let bound = layer(r#","scale":{"domainMax":200}"#, "");
    assert_eq!(ends(bound), pair("0", "200"));
}

#[test]
fn dashes_far_outside_of_a_clipped_view_are_limited() {
    let line = |clip: bool| {
        format!(
            r#"{{"mark":{{"type":"rule","clip":{clip},"strokeDash":[1,1]}},"data":{{"values":[{{"a":"A","v":1e9}}]}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"v","type":"quantitative","scale":{{"domain":[0,1]}}}}}}}}"#
        )
    };
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    for clip in [false, true] {
        let chart = parse_both(&line(clip));
        assert!(fulgur_chart::layout::build_scene_checked(&chart, &measurer).is_err());
    }
}

/// The tops and bottoms of the blue rectangles of a chart.
fn mark_spans(json: &str) -> Vec<(f64, f64)> {
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let mut spans = Vec::new();
    let mut pending = fulgur_chart::layout::build_scene(&parse_both(json), &measurer).items;
    pending.reverse();
    while let Some(item) = pending.pop() {
        match item {
            fulgur_chart::scene::Prim::Group { children, .. } => {
                pending.extend(children.into_iter().rev());
            }
            fulgur_chart::scene::Prim::Rect { y, h, fill, .. }
                if (fill.r, fill.g, fill.b) == (0x4c, 0x78, 0xa8) =>
            {
                spans.push((y, y + h));
            }
            _ => {}
        }
    }
    spans
}

#[test]
fn unstacked_bars_start_where_the_scale_says() {
    // Two bars on a view of 100 px, one of them twice as high as the other.
    let spans = |scale: &str| {
        mark_spans(&format!(
            r#"{{"height":100,"mark":"bar","data":{{"values":[{{"a":"p","b":30}},{{"a":"q","b":60}}]}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","stack":null,"scale":{scale}}}}}}}"#
        ))
    };
    let heights = |scale: &str| -> Vec<f64> {
        let spans = spans(scale);
        spans.iter().map(|(top, end)| (end - top).round()).collect()
    };
    // Zero is outside of the view, but the scale has it.
    assert_eq!(heights(r#"{"domainMin":20,"nice":false}"#), [75.0, 150.0]);
    // A domain without zero starts at its first value, also when that is the last one.
    assert_eq!(heights(r#"{"domain":[20,60]}"#), [25.0, 100.0]);
    assert_eq!(heights(r#"{"domain":[100,0]}"#), [70.0, 40.0]);
    // The bounds decide which value comes first.
    assert_eq!(
        heights(r#"{"domain":[60,20],"domainMax":120}"#),
        [50.0, 0.0]
    );
}

#[test]
fn stacks_in_a_composition_keep_their_zero() {
    let view = r#"{"mark":"bar","data":{"values":[{"a":"p","b":30},{"a":"q","b":60}]},"encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":{"zero":false}}}}"#;
    for json in [
        view.to_owned(),
        format!(r#"{{"hconcat":[{view}]}}"#),
        format!(r#"{{"layer":[{view}]}}"#),
    ] {
        assert_eq!(y_labels(&json).last().unwrap(), "0", "{json}");
    }
}

#[test]
fn padding_must_leave_room_for_the_scale() {
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    for (padding, valid) in [(20, true), (100, false), (300, false)] {
        let chart = parse_both(&bars(&format!(r#"{{"padding":{padding}}}"#)));
        let scene = fulgur_chart::layout::build_scene_checked(&chart, &measurer);
        assert_eq!(scene.is_ok(), valid, "{padding}");
    }
}

#[test]
fn error_marks_leave_a_narrow_domain_unless_clipped() {
    for mark in ["errorbar", "errorband"] {
        let mark = |clip: bool| {
            format!(
                r#"{{"height":100,"mark":{{"type":"{mark}","clip":{clip}}},"data":{{"values":[{{"a":"p","lo":0,"hi":40}},{{"a":"q","lo":0,"hi":40}}]}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"lo","type":"quantitative","scale":{{"domain":[10,20]}}}},"y2":{{"field":"hi"}}}}}}"#
            )
        };
        // The marks span 400 px around the view of 100.
        let grown = height(&mark(false)) - height(&mark(true));
        assert!((grown - 300.0).abs() < 40.0, "{grown}");
    }
}

#[test]
fn a_reversed_boxplot_keeps_its_box() {
    let plot = |scale: &str| {
        mark_spans(&format!(
            r#"{{"height":100,"mark":"boxplot","data":{{"values":[{{"v":10}},{{"v":20}},{{"v":30}},{{"v":40}},{{"v":50}}]}},"encoding":{{"y":{{"field":"v","type":"quantitative","scale":{scale}}}}}}}"#
        ))
    };
    let (straight, reversed) = (plot("{}"), plot(r#"{"reverse":true}"#));
    assert_eq!((straight.len(), reversed.len()), (1, 1));
    let height = |(top, end): (f64, f64)| end - top;
    assert!((height(straight[0]) - 40.0).abs() < 1e-6);
    assert!((height(reversed[0]) - 40.0).abs() < 1e-6);
}

#[test]
fn joined_domains_start_marks_at_zero_only_if_one_of_them_does() {
    let heights = |bar: &str, point: &str| -> Vec<f64> {
        let view = |mark: &str, stack: &str, domain: &str| {
            format!(
                r#"{{"mark":"{mark}","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"{stack},"scale":{{"domain":{domain}}}}}}}}}"#
            )
        };
        let json = format!(
            r#"{{"height":100,"data":{{"values":[{{"a":"p","b":20}}]}},"layer":[{},{}]}}"#,
            view("bar", r#","stack":null"#, bar),
            view("point", "", point)
        );
        let spans = mark_spans(&json);
        spans.iter().map(|(top, end)| (end - top).round()).collect()
    };
    // The scale runs from -20 to 80 each time.
    assert_eq!(heights("[-20,-10]", "[10,80]"), [40.0]);
    assert_eq!(heights("[-20,10]", "[10,80]"), [20.0]);
    // Also where a bound cuts it off: the scale runs from 10 to 80.
    let bound = r#"[-20,80],"domainMin":10"#;
    assert_eq!(heights("[10,60]", bound), [29.0]);
}

#[test]
fn clipped_bands_keep_the_slope_of_their_edges() {
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let json = r#"{"width":200,"height":100,"data":{"values":[{"a":0,"b":44,"c":46},{"a":1,"b":10,"c":80},{"a":2,"b":45,"c":45.5}]},"mark":{"type":"area","clip":true},"encoding":{"x":{"field":"a","type":"ordinal"},"y":{"field":"b","type":"quantitative","scale":{"domain":[40,50]}},"y2":{"field":"c"}}}"#;
    let mut pending = fulgur_chart::layout::build_scene(&parse_both(json), &measurer).items;
    let mut heights = Vec::new();
    while let Some(item) = pending.pop() {
        match item {
            fulgur_chart::scene::Prim::Group { children, .. } => pending.extend(children),
            fulgur_chart::scene::Prim::ClippedPath { d, .. } => {
                let numbers: Vec<f64> = d
                    .split([' ', ',', 'M', 'L', 'Z'])
                    .filter_map(|n| n.parse().ok())
                    .collect();
                let ys: Vec<f64> = numbers.iter().skip(1).step_by(2).copied().collect();
                let low = ys.iter().copied().fold(f64::INFINITY, f64::min);
                heights.push((ys.iter().copied().fold(low, f64::max) - low).round());
            }
            _ => {}
        }
    }
    // 70 of the 10 units that 100 px show.
    assert_eq!(heights, [700.0]);
}

#[test]
fn only_stacked_bars_keep_their_zero() {
    let labels = |encoding: &str| {
        y_labels(&format!(
            r#"{{"width":100,"height":100,"mark":"bar","data":{{"values":[{{"a":"p","g":"u","b":30}},{{"a":"p","g":"v","b":45}},{{"a":"q","g":"u","b":60}},{{"a":"q","g":"v","b":50}}]}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"xOffset":{{"field":"g"}},"color":{{"field":"g","type":"nominal"}},"y":{{"field":"b","type":"quantitative",{encoding}"scale":{{"zero":false}}}}}}}}"#
        ))
    };
    // One aggregate for each group has nothing to stack, but single records stack.
    assert_eq!(labels(r#""aggregate":"mean","#).last().unwrap(), "30");
    assert_eq!(labels("").last().unwrap(), "0");

    let view = r#"{"height":100,"mark":"bar","data":{"values":[{"a":"p","b":130},{"a":"q","b":145}]},"encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","aggregate":"mean","scale":{"zero":false}}}}"#;
    let alone = y_labels(view);
    assert_eq!(alone.last().unwrap(), "130");
    assert_eq!(y_labels(&format!(r#"{{"layer":[{view}]}}"#)), alone);
    assert_eq!(y_labels(&format!(r#"{{"hconcat":[{view}]}}"#)), alone);
}

#[test]
fn bars_without_types_stack_along_their_values() {
    let from_zero = |kind: &str| {
        let spec = parse_both(&format!(
            r#"{{"mark":"bar","data":{{"values":[{{"a":"p","b":30}},{{"a":"q","b":60}}]}},"encoding":{{"y":{{"field":"a"}},"x":{{"field":"b",{kind}"scale":{{"domain":[20,60]}}}}}}}}"#
        ));
        let stacked = |axis: &fulgur_chart::ir::AxisSpec| axis.ticks.vega.unwrap().from_zero;
        (
            stacked(&spec.x_axis),
            spec.y_axis
                .ticks
                .vega
                .is_some_and(|_| stacked(&spec.y_axis)),
        )
    };
    assert_eq!(from_zero(""), (true, false));
    assert_eq!(from_zero(r#""type":"quantitative","#), (true, false));
}

#[test]
fn scales_of_binned_points_cover_all_bins() {
    let view = |scale: &str| {
        format!(
            r#"{{"mark":"point","data":{{"values":[{{"a":31,"b":1}},{{"a":52,"b":2}}]}},"encoding":{{"y":{{"field":"a","type":"quantitative","bin":{{"step":10}},"scale":{scale}}},"x":{{"field":"b","type":"quantitative"}}}}}}"#
        )
    };
    let domain = |scale: &str| {
        let axis = parse_both(&view(scale)).y_axis;
        (axis.min.unwrap(), axis.max.unwrap(), axis.ticks.reverse)
    };
    assert_eq!(domain("{}"), (30.0, 60.0, false));
    assert_eq!(domain(r#"{"reverse":true}"#), (30.0, 60.0, true));
    assert_eq!(domain(r#"{"zero":true}"#), (0.0, 60.0, false));
    assert_eq!(domain(r#"{"domainMin":-5}"#), (-5.0, 60.0, false));
    assert_eq!(domain(r#"{"domain":[10,80]}"#), (10.0, 80.0, false));
    assert!(vegalite::parse(&view(r#"{"domainMax":30}"#), false).is_err());
    // Vega finds no bins in a domain that runs downwards.
    let turned = y_labels(&view(r#"{"domain":[60,20]}"#));
    assert!(turned.iter().all(|label| label == "2.0"), "{turned:?}");
    // Unless zero turns the domain around.
    let zero = view(r#"{"domain":[90,50],"zero":true}"#);
    assert_eq!(y_labels(&zero)[..3], ["50", "40", "30"]);
    // The axis has ticks at the bins alone.
    let wide = view(r#"{"domain":[0,100]}"#);
    for json in [format!(r#"{{"layer":[{wide}]}}"#), wide] {
        let mut labels = y_labels(&json);
        // The last label of the other axis.
        labels.retain(|label| label != "2.0");
        assert!(!labels.is_empty(), "{json}");
        assert!(
            labels
                .iter()
                .all(|label| (30.0..=60.0).contains(&label.parse::<f64>().unwrap())),
            "{labels:?}"
        );
    }
}

#[test]
fn null_ranges_leave_bars_stacked() {
    let json = bars(r#"{"zero":false}"#);
    let null = json.replace(r#""encoding":{"#, r#""encoding":{"x2":null,"#);
    assert_ne!(json, null);
    let from_zero = |json: &str| {
        let spec = vegalite::parse(json, false).unwrap();
        spec.y_axis.ticks.vega.unwrap().from_zero
    };
    assert!(from_zero(&json) && from_zero(&null));
}
