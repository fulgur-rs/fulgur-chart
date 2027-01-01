//! Vega-Lite `encoding.<x|y>.scale` on quantitative position channels.
#![cfg(feature = "vegalite")]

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
fn null_scales_are_only_accepted_on_numbers() {
    // The values are pixels, without an axis.
    let numbers = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":null}}"#,
    );
    let categories = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal","scale":null},"y":{"field":"b","type":"quantitative"}}"#,
    );
    for strict in [false, true] {
        vegalite::parse(&numbers, strict).unwrap();
        let error = vegalite::parse(&categories, strict).unwrap_err();
        assert!(error.contains("encoding.x.scale null"), "{error}");
    }
}

#[test]
fn unsupported_scales_are_rejected_in_both_modes() {
    let cases = [
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"type":"quantile"}}}"#,
        ),
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"domain":[10,10]}}}"#,
        ),
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"domainMin":5,"domainMax":1}}}"#,
        ),
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal","scale":{"type":"linear"}},"y":{"field":"b"}}"#,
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

/// A line or point over dates, with `x_scale` on them.
fn dated(mark: &str, x_scale: &str) -> String {
    format!(
        r#"{{"mark":"{mark}","data":{{"values":[{{"t":"2024-01-17","v":1}},{{"t":"2024-03-02","v":4}},{{"t":"2024-07-09","v":2}}]}},
        "encoding":{{"x":{{"field":"t","type":"temporal","scale":{x_scale}}},"y":{{"field":"v","type":"quantitative"}}}}}}"#
    )
}

/// The centers of the circles of a chart along x, from the left edge of its plot.
fn centers(json: &str) -> Vec<f64> {
    let svg = fulgur_chart::render::render_chart(&parse_both(json));
    let number = |text: &str, key: &str| -> Option<f64> {
        text.split_once(key)?.1.split_once('"')?.0.parse().ok()
    };
    // The y axis title is the only text left of the plot whose place does not change.
    svg.split("<circle")
        .skip(1)
        .filter_map(|circle| number(circle, "cx=\""))
        .collect()
}

#[test]
fn temporal_scales_set_the_domain() {
    const JANUARY: f64 = 1_704_067_200_000.0;
    const SEPTEMBER: f64 = 1_725_148_800_000.0;
    for domain in [
        r#"["2024-01-01","2024-09-01"]"#,
        "[1704067200000,1725148800000]",
        r#"[{"year":2024},{"year":2024,"month":"sep"}]"#,
    ] {
        let line = parse_both(&dated("line", &format!(r#"{{"domain":{domain}}}"#)));
        assert_eq!(
            (line.x_axis.min, line.x_axis.max),
            (Some(JANUARY), Some(SEPTEMBER)),
            "{domain}"
        );
    }
    let turned = parse_both(&dated("line", r#"{"domain":["2024-09-01","2024-01-01"]}"#));
    assert_eq!(turned.x_axis.min, Some(JANUARY));
    assert!(turned.x_axis.ticks.reverse);
    // A single time unit reads its own values.
    let years = dated("line", r#"{"domain":[2020,2025]}"#)
        .replace(r#""type":"temporal","#, r#""timeUnit":"year","#);
    assert_eq!(parse_both(&years).x_axis.min, Some(1_577_836_800_000.0));
}

#[test]
fn temporal_scales_place_the_marks() {
    let plain = centers(&dated("point", "{}"));
    let width = plain[2] - plain[0];
    assert_eq!(width, 300.0);
    let turned = centers(&dated("point", r#"{"reverse":true}"#));
    assert_eq!((turned[0] - turned[2], turned[0]), (300.0, plain[2]));
    let padded = centers(&dated("point", r#"{"padding":30}"#));
    assert_eq!((padded[2] - padded[0]).round(), 240.0);
    // January 1st to August 1st, 213 days.
    for nice in [
        "true",
        r#""month""#,
        r#"{"interval":"month","step":1}"#,
        // Vega does not know this name of a unit and falls back to `true`.
        r#""hour""#,
    ] {
        let rounded = centers(&dated("point", &format!(r#"{{"nice":{nice}}}"#)));
        let expected = 300.0 * 174.0 / 213.0;
        assert!((rounded[2] - rounded[0] - expected).abs() < 0.02, "{nice}");
    }
}

#[test]
fn invalid_temporal_scales_are_rejected() {
    for scale in [
        r#"{"domain":["2024-01-01"]}"#,
        r#"{"domain":["2024-01-01","never"]}"#,
        r#"{"domain":["2024-01-01","2024-01-01"]}"#,
        r#"{"domainMin":true}"#,
        r#"{"nice":"fortnight"}"#,
        r#"{"nice":-1}"#,
        r#"{"nice":{"interval":"month","step":0}}"#,
        r#"{"nice":{"interval":"quarter","step":2}}"#,
        r#"{"nice":{"interval":"month","stepp":2}}"#,
        r#"{"padding":-1}"#,
        r#"{"type":"log"}"#,
        r#"{"exponent":2}"#,
    ] {
        for strict in [false, true] {
            let error = vegalite::parse(&dated("line", scale), strict).unwrap_err();
            assert!(error.contains("encoding.x.scale"), "{scale}: {error}");
        }
    }
}

#[test]
fn views_that_share_a_time_scale_merge_it() {
    let layered = |own: &str, other: &str| {
        let view = |scale: &str| {
            format!(
                r#"{{"mark":"point","encoding":{{"x":{{"field":"t","type":"temporal","scale":{scale}}},"y":{{"field":"v","type":"quantitative"}}}}}}"#
            )
        };
        let data = r#"{"values":[{"t":"2024-01-01","v":1},{"t":"2024-01-31","v":4}]}"#;
        format!(
            r#"{{"data":{data},"layer":[{},{}]}}"#,
            view(own),
            view(other)
        )
    };
    let both = centers(&layered(
        r#"{"domain":["2024-01-01","2024-03-01"]}"#,
        r#"{"reverse":true}"#,
    ));
    // Half of the shared domain, for the points of both views, and turned around.
    assert_eq!(both.len(), 4);
    assert_eq!((both[0] - both[1]).round(), 150.0);
    assert_eq!((both[2] - both[3]).round(), 150.0);
}

/// Horizontal spans of the bars of a chart.
fn bar_spans(scale: &str) -> Vec<(f64, f64)> {
    let json = spec(
        "bar",
        &format!(
            r#"{{"x":{{"field":"a","type":"nominal","scale":{scale}}},"y":{{"field":"b","type":"quantitative"}}}}"#
        ),
    );
    // Categories without data are NaN, which `parse_both` can't compare.
    let svg = fulgur_chart::render::render_chart(&vegalite::parse(&json, true).unwrap());
    let number = |text: &str, key: &str| -> f64 {
        let rest = text.split_once(key).unwrap().1;
        rest.split_once('"').unwrap().0.parse().unwrap()
    };
    let bars: Vec<(f64, f64)> = svg
        .split("<rect")
        .skip(1)
        .filter(|rect| rect.split('>').next().unwrap().contains("#4c78a8"))
        .map(|rect| (number(rect, " x=\""), number(rect, " width=\"")))
        .collect();
    assert_eq!(bars.len(), 4, "{svg}");
    bars
}

#[test]
fn band_scales_space_the_bars() {
    // Four bands in 300 px: the step is 300 / (4 - inner + 2 * outer).
    for (scale, step, band) in [
        ("{}", 300.0 / 4.0, 0.9),
        (r#"{"padding":0.5}"#, 300.0 / 4.5, 0.5),
        (r#"{"paddingInner":0.4}"#, 300.0 / 4.0, 0.6),
        (r#"{"paddingInner":0,"paddingOuter":1}"#, 300.0 / 6.0, 1.0),
        (
            r#"{"round":true,"paddingInner":0,"paddingOuter":0.1}"#,
            71.0,
            1.0,
        ),
    ] {
        let bars = bar_spans(scale);
        assert!(
            (bars[1].0 - bars[0].0 - step).abs() < 0.02,
            "{scale}: {bars:?}"
        );
        assert!((bars[0].1 - step * band).abs() < 0.02, "{scale}: {bars:?}");
    }
    // Everything that is left over goes to the right.
    let left = bar_spans(r#"{"paddingInner":0,"paddingOuter":1,"align":0}"#);
    let middle = bar_spans(r#"{"paddingInner":0,"paddingOuter":1}"#);
    assert!((middle[0].0 - left[0].0 - 50.0).abs() < 0.02);
    let turned = bar_spans(r#"{"reverse":true}"#);
    let plain = bar_spans("{}");
    assert!((turned[0].0 - plain[3].0).abs() < 0.02);
}

#[test]
fn band_domains_order_and_add_categories() {
    let bars = bar_spans(r#"{"domain":["D","X","C","B","A"]}"#);
    let step = 60.0;
    // X has no bar.
    for (bar, place) in bars.iter().zip([0.0, 2.0, 3.0, 4.0]) {
        assert!((bar.0 - bars[0].0 - place * step).abs() < 0.02, "{bars:?}");
    }
    let json = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal","scale":{"domain":["A","B"]}},"y":{"field":"b","type":"quantitative"}}"#,
    );
    let error = vegalite::parse(&json, false).unwrap_err();
    assert!(error.contains("encoding.x.scale.domain has no"), "{error}");
}

#[test]
fn views_with_a_step_grow_with_their_paddings() {
    let width = |scale: &str| {
        let json = format!(
            r#"{{"mark":"bar","data":{DATA},"encoding":{{"x":{{"field":"a","type":"nominal","scale":{scale}}},"y":{{"field":"b","type":"quantitative"}}}}}}"#
        );
        parse_both(&json).width
    };
    let plain = width("{}");
    assert!((width(r#"{"paddingOuter":1}"#) - plain - 38.0).abs() < 0.02);
}

#[test]
fn bars_on_a_point_scale_fit_the_default_step() {
    let bars = bar_spans(r#"{"type":"point"}"#);
    assert!((bars[1].0 - bars[0].0 - 75.0).abs() < 0.02, "{bars:?}");
    // 2 px less than 20 px, whatever the real step is.
    assert!((bars[0].1 - 18.0).abs() < 0.02, "{bars:?}");
}

#[test]
fn selections_bound_to_scales_clip_the_marks() {
    let chart = |mark: &str, param: &str| {
        format!(
            r#"{{"mark":{mark},"params":[{param}],"data":{{"values":[{{"a":1,"b":1}},{{"a":5,"b":2}},{{"a":9,"b":3}}]}},
            "encoding":{{"x":{{"field":"a","type":"quantitative","scale":{{"domain":[2,8]}}}},"y":{{"field":"b","type":"quantitative"}}}}}}"#
        )
    };
    let clips = |json: &str| {
        let chart = vegalite::parse(json, false).unwrap();
        fulgur_chart::render::render_chart(&chart).contains("clip-path")
    };
    let bound = r#"{"name":"grid","select":"interval","bind":"scales"}"#;
    assert!(clips(&chart(r#""point""#, bound)));
    assert!(clips(&chart(r#""tick""#, bound)));
    assert!(!clips(&chart(r#"{"type":"point","clip":false}"#, bound)));
    for other in [
        r#"{"name":"brush","select":"interval"}"#,
        r#"{"name":"pick","select":"point"}"#,
        r#"{"name":"grid","select":{"type":"interval","resolve":"union"},"bind":"scales"}"#,
        r#"{"name":"grid","select":{"type":"interval","encodings":[]},"bind":"scales"}"#,
    ] {
        assert!(!clips(&chart(r#""point""#, other)), "{other}");
    }
    let valued = chart(
        r#""point""#,
        r#"{"name":"grid","select":"interval","bind":"scales","value":{"x":[7,3]}}"#,
    );
    let axis = vegalite::parse(&valued, false).unwrap().x_axis;
    assert_eq!((axis.min, axis.max), (Some(3.0), Some(7.0)));
}

#[test]
fn bound_scales_clip_every_view_that_shares_them() {
    let clipped = |extra: &str, key: &str| {
        let view = |params: &str| {
            format!(
                r#"{{"mark":"point",{params}"encoding":{{"x":{{"field":"a","type":"quantitative"}},"y":{{"field":"b","type":"quantitative"}}}}}}"#
            )
        };
        let bound = r#""params":[{"name":"grid","select":"interval","bind":"scales"}],"#;
        let json = format!(
            r#"{{"data":{{"values":[{{"a":1,"b":1}},{{"a":5,"b":2}}]}},{extra}"{key}":[{},{}]}}"#,
            view(""),
            view(bound)
        );
        let chart = vegalite::parse(&json, false).unwrap();
        let svg = fulgur_chart::render::render_chart(&chart);
        svg.matches("clip-path=").count()
    };
    let one = clipped("", "hconcat");
    let shared = r#""resolve":{"scale":{"x":"shared"}},"#;
    assert!(one > 0);
    assert_eq!(clipped(shared, "hconcat"), 2 * one);
    assert_eq!(clipped("", "layer"), 2 * one);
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
            "bar",
            r#"{"x":{"field":"a","type":"nominal","scale":{"domain":["A",1],"paddingInner":0.2,"align":0}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "bar",
            r#"{"x":{"field":"a","type":"nominal","scale":{"nice":true,"zero":false}},"y":{"field":"b","type":"quantitative"}}"#,
        ),
        (
            "line",
            r#"{"x":{"field":"a","type":"temporal","scale":{"nice":"month","zero":false}},"y":{"field":"b"}}"#,
        ),
        (
            "line",
            r#"{"x":{"field":"a","type":"nominal","scale":{"type":"point","padding":1}},"y":{"field":"b"}}"#,
        ),
        (
            "line",
            r#"{"x":{"field":"a","type":"temporal","scale":{"domain":["2024",{"year":2025}],"nice":{"interval":"month","step":3}}},"y":{"field":"b"}}"#,
        ),
        (
            "rect",
            r#"{"x":{"field":"a","type":"ordinal","scale":{"round":true}},"y":{"field":"b","type":"ordinal"},"color":{"field":"b","type":"quantitative"}}"#,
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
        (
            "point",
            r#"{"x":{"field":"b","type":"quantitative","scale":{"type":"log","base":2,"clamp":true}},"y":{"field":"b","type":"quantitative","scale":{"type":"pow","exponent":0.5}}}"#,
        ),
        (
            "point",
            r#"{"x":{"field":"b","type":"quantitative","scale":{"type":"symlog","constant":10}},"y":{"field":"b","type":"quantitative","scale":{"type":"sqrt"}}}"#,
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
    for scale in [
        r#"{"reverse":1}"#,
        r#"{"type":"quantile"}"#,
        r#"{"domain":0}"#,
    ] {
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
    // Categories that the domain leaves out are errors too.
    for kind in ["nominal", "ordinal"] {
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

/// The bounds of an axis, and whether it is reversed.
type Domain = (Option<f64>, Option<f64>, bool);

/// The first domain of x that a chart with `params` and the views `body` starts with.
fn first_domain(body: &str) -> Result<Vec<Domain>, String> {
    fn collect(node: &fulgur_chart::ir::VegaCompositionNode, out: &mut Vec<Domain>) {
        use fulgur_chart::ir::VegaCompositionNode::{Concat, Layer, Unit};
        match node {
            Unit(leaf) => {
                let axis = &leaf.spec.x_axis;
                out.push((axis.min, axis.max, axis.ticks.reverse));
            }
            Layer(layer) => layer.children.iter().for_each(|child| collect(child, out)),
            Concat(concat) => concat.children.iter().for_each(|child| collect(child, out)),
        }
    }
    let json = format!(r#"{{"data":{{"values":[{{"a":1,"b":1}},{{"a":9,"b":2}}]}},{body}}}"#);
    let chart = vegalite::parse(&json, false)?;
    let mut domains = Vec::new();
    match &chart.kind {
        fulgur_chart::ir::ChartKind::VegaComposition(composition) => {
            collect(composition, &mut domains);
        }
        _ => domains.push((
            chart.x_axis.min,
            chart.x_axis.max,
            chart.x_axis.ticks.reverse,
        )),
    }
    Ok(domains)
}

fn point_view(scale: &str, params: &str) -> String {
    format!(
        r#""mark":"point",{params}"encoding":{{"x":{{"field":"a","type":"quantitative","scale":{scale}}},"y":{{"field":"b","type":"quantitative"}}}}"#
    )
}

const VALUED: &str =
    r#""params":[{"name":"g","select":"interval","bind":"scales","value":{"x":[3,7]}}],"#;

#[test]
fn the_value_of_a_bound_selection_replaces_the_domain_of_its_group() {
    let up = (Some(3.0), Some(7.0), false);
    for scale in [
        "{}",
        r#"{"zero":true}"#,
        r#"{"nice":true,"padding":9}"#,
        r#"{"domain":[0,50]}"#,
        r#"{"domainMax":60}"#,
    ] {
        let (other, bound) = (point_view(scale, ""), point_view("{}", VALUED));
        let layers = format!(r#""layer":[{{{other}}},{{{bound}}}]"#);
        assert_eq!(first_domain(&layers).unwrap(), [up, up], "{scale}");
    }
    // The direction of the domain stays.
    let down = point_view(r#"{"domain":[50,0]}"#, VALUED);
    assert_eq!(first_domain(&down).unwrap(), [(Some(3.0), Some(7.0), true)]);
}

#[test]
fn concatenated_views_do_not_start_with_the_value_of_a_selection() {
    let view = point_view(r#"{"domain":[0,20]}"#, VALUED);
    let own = (Some(0.0), Some(20.0), false);
    for body in [
        format!(r#""hconcat":[{{{view}}}]"#),
        format!(r#""layer":[{{"layer":[{{{view}}}]}}]"#),
    ] {
        assert_eq!(first_domain(&body).unwrap(), [own], "{body}");
    }
}

#[test]
fn selections_project_only_channels_with_a_plain_field() {
    let clips = |encoding: &str, param: &str| {
        let json = format!(
            r#"{{"data":{DATA},"mark":"point","params":[{{"name":"g","bind":"scales",{param}}}],"encoding":{encoding}}}"#
        );
        let chart = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
        fulgur_chart::render::render_chart(&chart).contains("clip-path")
    };
    let encoding = |y: &str| format!(r#"{{"x":{{"field":"a","type":"nominal"}},"y":{y}}}"#);
    let plain = encoding(r#"{"field":"b","type":"quantitative"}"#);
    let mean = encoding(r#"{"field":"b","type":"quantitative","aggregate":"mean"}"#);
    let any = r#""select":"interval""#;
    assert!(clips(&plain, any));
    assert!(!clips(&mean, any));
    // The keys of a value stand for the channels, and `fields` have none.
    assert!(!clips(&plain, r#""select":"interval","value":{"x":[1,2]}"#));
    assert!(!clips(
        &plain,
        r#""select":{"type":"interval","fields":["b"]}"#
    ));
}

#[test]
fn oversized_selections_are_rejected() {
    let views = vec![format!("{{{}}}", point_view("{}", "")); 3].join(",");
    let params = |params: String| {
        first_domain(&format!(r#""params":[{params}],"layer":[{views}]"#)).unwrap_err()
    };
    let numbers = vec!["1"; 1000].join(",");
    let value = format!(
        r#"{{"name":"g","select":"interval","bind":"scales","value":{{"x":[{numbers}]}}}}"#
    );
    assert!(params(value).contains("two numbers or dates"));
    let many = vec![r#"{"name":"g","select":"interval","bind":"scales"}"#; 2000].join(",");
    assert!(params(many).contains("1024 selections"));
}

#[test]
fn a_lone_point_without_padding_stands_in_the_middle() {
    let json = |scale: &str| {
        format!(
            r#"{{"height":300,"data":{{"values":[{{"a":"A","b":3}}]}},"mark":"bar","encoding":{{"y":{{"field":"a","type":"nominal","scale":{scale}}},"x":{{"field":"b","type":"quantitative"}}}}}}"#
        )
    };
    let middle = |scale: &str| {
        let (from, to) = mark_spans(&json(scale))[0];
        (from + to) / 2.0
    };
    let expected = middle("{}");
    for scale in [
        r#"{"type":"point","padding":0}"#,
        r#"{"type":"point","padding":0,"reverse":true}"#,
        r#"{"paddingInner":0.8,"paddingOuter":0}"#,
    ] {
        assert!((middle(scale) - expected).abs() < 1e-6, "{scale}");
    }
}

/// The ends of the first rule.
fn first_rule(x: &str, y: &str) -> [fulgur_chart::ir::VegaRulePosition; 4] {
    let chart = parse_both(&format!(
        r#"{{"width":200,"height":100,"data":{{"values":[{{"a":"A","t":"2024-01-01"}},{{"a":"B","t":"2024-01-11"}}]}},"mark":"rule","encoding":{{"x":{x},"y":{y}}}}}"#
    ));
    let fulgur_chart::ir::ChartKind::VegaRule(rule) = &chart.kind else {
        panic!("{:?}", chart.kind);
    };
    let segment = &rule.segments[0];
    [segment.x1, segment.y1, segment.x2, segment.y2]
}

#[test]
fn rules_start_at_the_first_value_of_a_domain() {
    use fulgur_chart::ir::VegaRulePosition::DomainStart;
    let (names, dates) = (
        r#"{"field":"a","type":"nominal","scale":{"padding":0.4}}"#,
        r#"{"field":"t","type":"temporal","scale":{"reverse":true}}"#,
    );
    assert!(first_rule(names, dates).contains(&DomainStart));
    // One channel alone: the rule crosses the view.
    let alone = parse_both(&spec("rule", &format!(r#"{{"x":{names}}}"#)));
    assert!(!format!("{:?}", alone.kind).contains("DomainStart"));
}

#[test]
fn labels_of_a_descending_domain_are_thinned_from_its_start() {
    let labels = |domain: &str| {
        let json = format!(
            r#"{{"width":300,"data":{{"values":[{{"t":"2024-02-01","b":1}}]}},"mark":"point","encoding":{{"x":{{"field":"t","type":"temporal","scale":{{"domain":{domain}}}}},"y":{{"field":"b","type":"quantitative"}}}}}}"#
        );
        fulgur_chart::render::render_chart(&parse_both(&json))
    };
    let up = labels(r#"["2024-01-01","2024-10-01"]"#);
    assert!(up.contains(">March<") && !up.contains(">October<"), "{up}");
    let down = labels(r#"["2024-10-01","2024-01-01"]"#);
    assert!(
        down.contains(">October<") && !down.contains(">March<"),
        "{down}"
    );
}

#[test]
fn small_nice_counts_keep_their_fraction() {
    let years = |nice: &str| {
        let json = format!(
            r#"{{"data":{{"values":[{{"t":"2024-01-03","b":1}},{{"t":"2024-09-05","b":1}}]}},"mark":"point","encoding":{{"x":{{"field":"t","type":"temporal","scale":{{"nice":{nice}}}}},"y":{{"field":"b","type":"quantitative"}}}}}}"#
        );
        fulgur_chart::render::render_chart(&parse_both(&json)).contains(">2025<")
    };
    // Half a tick asks for steps of half a year, which d3 has none of.
    assert!(!years("0.5"));
    assert!(years("1"));
}

#[test]
fn discrete_time_units_take_the_numbers_of_a_domain() {
    let chart = vegalite::parse(
        r#"{"data":{"values":[{"t":"2024-02-03","b":1}]},"mark":"bar","encoding":{"x":{"field":"t","timeUnit":"month","type":"ordinal","scale":{"domain":[1,2,3]}},"y":{"field":"b","type":"quantitative"}}}"#,
        true,
    )
    .unwrap();
    assert_eq!(chart.categories, ["Jan", "Feb", "Mar"]);
}

#[test]
fn large_domains_are_rejected_before_they_are_copied() {
    let names = |prefix: usize, count: usize| {
        let names: Vec<String> = (0..count).map(|i| format!("\"{prefix}_{i}\"")).collect();
        names.join(",")
    };
    let grid = format!(
        r#"{{"data":{{"values":[{{"a":"0_0","b":"0_0","v":1}}]}},"mark":"rect","encoding":{{"x":{{"field":"a","type":"nominal","scale":{{"domain":[{0}]}}}},"y":{{"field":"b","type":"nominal","scale":{{"domain":[{0}]}}}},"color":{{"field":"v","type":"quantitative"}}}}}}"#,
        names(0, 2000)
    );
    let error = vegalite::parse(&grid, false).unwrap_err();
    assert!(error.contains("2000 × 2000 cells"), "{error}");
    let views: Vec<String> = (0..60)
        .map(|view| {
            format!(
                r#"{{"data":{{"values":[{{"a":"{view}_0","b":1}}]}},"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal","scale":{{"domain":[{}]}}}},"y":{{"field":"b","type":"quantitative"}}}}}}"#,
                names(view, 300)
            )
        })
        .collect();
    let error = vegalite::parse(
        &format!(r#"{{"width":300,"layer":[{}]}}"#, views.join(",")),
        false,
    )
    .unwrap_err();
    assert!(error.contains("18000 categories in 60 views"), "{error}");
}

#[test]
fn rounded_bands_line_up_with_a_boxplot() {
    let json = format!(
        r#"{{"height":131,"data":{DATA},"encoding":{{"y":{{"field":"a","type":"nominal","scale":{{"round":true,"padding":0.3}}}},"x":{{"field":"b","type":"quantitative"}}}},"layer":[{{"mark":"bar"}},{{"mark":"boxplot"}}]}}"#
    );
    let spans = mark_spans(&json);
    assert_eq!(spans.len(), 8);
    let (bars, boxes) = spans.split_at(4);
    for (index, (bar, other)) in bars.iter().zip(boxes).enumerate() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        // Whole pixels: bands of 21 every 30.
        assert!(near(bar.1 - bar.0, 21.0), "{spans:?}");
        assert!(near(bar.0 - bars[0].0, 30.0 * index as f64), "{spans:?}");
        assert!(near(bar.0 + bar.1, other.0 + other.1), "{spans:?}");
    }
}

#[test]
fn bound_scales_clip_paths_over_bins() {
    for mark in ["line", "area", "trail"] {
        let json = format!(
            r#"{{"data":{{"values":[{{"a":5,"b":10}},{{"a":25,"b":90}},{{"a":75,"b":40}}]}},"mark":"{mark}","params":[{{"name":"g","select":"interval","bind":"scales"}}],"encoding":{{"x":{{"field":"a","type":"quantitative","bin":true}},"y":{{"field":"b","type":"quantitative","scale":{{"domain":[20,60]}}}}}}}}"#
        );
        let chart = vegalite::parse(&json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
        let svg = fulgur_chart::render::render_chart(&chart);
        assert!(svg.contains("clip-path"), "{mark}: {svg}");
    }
}

#[test]
fn band_domains_keep_the_colors_of_single_bars() {
    let json = format!(
        r##"{{"data":{DATA},"mark":"bar","encoding":{{"x":{{"field":"a","type":"nominal","scale":{{"domain":["D","C","B","A"]}}}},"y":{{"field":"b","type":"quantitative"}},"color":{{"value":"#4c78a8","condition":{{"test":"datum.a == 'A'","value":"#ff0000"}}}}}}}}"##
    );
    let chart = parse_both(&json);
    assert_eq!(chart.categories, ["D", "C", "B", "A"]);
    let red: Vec<bool> = chart.series[0]
        .fill
        .iter()
        .map(|color| (color.r, color.g) == (255, 0))
        .collect();
    assert_eq!(red, [false, false, false, true]);
}

#[test]
fn band_domains_name_every_category_once() {
    let json = spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal","scale":{"domain":["C","B","A","D","C"]}},"y":{"field":"b","type":"quantitative"}}"#,
    );
    let error = vegalite::parse(&json, false).unwrap_err();
    assert!(error.contains("domain has C twice"), "{error}");
}

/// Points over `values`, with `scale` and `axis` on their y.
fn curved(values: &str, scale: &str, axis: &str) -> String {
    format!(
        r#"{{"width":300,"height":200,"mark":"point","data":{{"values":{values}}},"encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","scale":{scale},"axis":{axis}}}}}}}"#
    )
}

const POWERS: &str = r#"[{"a":"A","b":1},{"a":"B","b":10},{"a":"C","b":100},{"a":"D","b":1000}]"#;

#[test]
fn log_scales_space_powers_evenly() {
    let json = curved(POWERS, r#"{"type":"log"}"#, "{}");
    let marks = centers_y(&json);
    let gap = 200.0 / 3.0;
    for pair in marks.windows(2) {
        assert!((pair[0] - pair[1] - gap).abs() < 1e-6, "{marks:?}");
    }
    let labels = y_labels(&json);
    for power in ["1", "10", "100"] {
        assert!(labels.iter().any(|label| label == power), "{labels:?}");
    }
    // Vega-Lite rounds the domain outwards to whole powers of the base.
    let widened = curved(
        r#"[{"a":"A","b":3},{"a":"B","b":60}]"#,
        r#"{"type":"log","base":2}"#,
        "{}",
    );
    let y = value_axis(&widened);
    assert_eq!(
        (y["min"].as_f64(), y["max"].as_f64()),
        (Some(2.0), Some(64.0))
    );
    assert_eq!(
        y["ticks"],
        serde_json::json!([2.0, 4.0, 8.0, 16.0, 32.0, 64.0])
    );
}

/// The y axis that `inspect` shows.
fn value_axis(json: &str) -> serde_json::Value {
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let model = fulgur_chart::model::build_model(&parse_both(json), &measurer);
    serde_json::to_value(&model).unwrap()["axes"]["y"].clone()
}

/// The y of the marks, in the order of the data.
fn centers_y(json: &str) -> Vec<f64> {
    use fulgur_chart::scene::Prim;
    let measurer = fulgur_chart::text::TextMeasurer::new(fulgur_chart::font::DEFAULT_FONT).unwrap();
    let scene = fulgur_chart::layout::build_scene(&parse_both(json), &measurer);
    fn visit(items: &[Prim], found: &mut Vec<f64>) {
        for item in items {
            match item {
                Prim::Group { children, .. } => visit(children, found),
                Prim::Circle { cy, .. } => found.push(*cy),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    visit(&scene.items, &mut found);
    assert!(!found.is_empty(), "no points: {:?}", scene.items);
    found
}

#[test]
fn power_scales_bend_the_axis() {
    // How far up the view a quarter of the domain is.
    let quarter = |scale: &str| {
        let values = r#"[{"a":"A","b":0},{"a":"B","b":25},{"a":"C","b":100}]"#;
        let marks = centers_y(&curved(values, scale, "{}"));
        (marks[0] - marks[1]) / (marks[0] - marks[2])
    };
    let near = |scale: &str, expected: f64| {
        let found = quarter(scale);
        assert!((found - expected).abs() < 1e-6, "{scale}: {found}");
    };
    near(r#"{"type":"linear","exponent":2}"#, 0.25);
    near(r#"{"type":"sqrt"}"#, 0.5);
    near(r#"{"type":"pow"}"#, 0.25);
    near(r#"{"type":"pow","exponent":2}"#, 0.0625);
    near(r#"{"type":"symlog"}"#, 26f64.ln() / 101f64.ln());
    near(r#"{"type":"symlog","constant":25}"#, 2f64.ln() / 5f64.ln());
}

#[test]
fn clamped_marks_stay_in_the_view() {
    let marks = |scale: &str| centers_y(&curved(POWERS, scale, "{}"));
    let free = marks(r#"{"domain":[5,500]}"#);
    let clamped = marks(r#"{"domain":[5,500],"clamp":true}"#);
    assert!(
        (clamped[0] - clamped[3] - 200.0).abs() < 1e-6,
        "{clamped:?}"
    );
    assert!(free[0] - free[3] > 390.0, "{free:?}");
}

#[test]
fn log_scales_need_numbers_on_one_side_of_zero() {
    let zero = r#"[{"a":"A","b":0},{"a":"B","b":10}]"#;
    let negative = r#"[{"a":"A","b":-100},{"a":"B","b":-1}]"#;
    let mixed = r#"[{"a":"A","b":-100},{"a":"B","b":1}]"#;
    let log = r#"{"type":"log"}"#;
    parse_both(&curved(negative, log, "{}"));
    for (json, reason) in [
        (curved(zero, log, "{}"), "above zero"),
        (curved(mixed, log, "{}"), "above zero"),
        (
            curved(POWERS, r#"{"type":"log","domain":[0,10]}"#, "{}"),
            "above zero",
        ),
        // Bars stack from zero unless told otherwise.
        (bars(log), "stack to null"),
        (curved(POWERS, r#"{"type":"log","base":1}"#, "{}"), "base"),
        (
            curved(POWERS, r#"{"type":"pow","exponent":0}"#, "{}"),
            "exponent",
        ),
        (
            curved(POWERS, r#"{"type":"symlog","constant":-1}"#, "{}"),
            "constant",
        ),
        (curved(POWERS, r#"{"clamp":1}"#, "{}"), "clamp"),
    ] {
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(reason), "{json}: {error}");
        }
    }
}

#[test]
fn views_share_the_type_of_a_scale() {
    let layered = |scale: &str| {
        format!(
            r#"{{"width":300,"height":200,"data":{{"values":{POWERS}}},"layer":[{{"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative"}}}}}},{{"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","scale":{scale}}}}}}}]}}"#
        )
    };
    let marks = centers_y(&layered(r#"{"type":"log"}"#));
    // Both layers are on the log scale.
    assert_eq!(marks.len(), 8);
    assert_eq!(marks[..4], marks[4..]);
    let gap = marks[0] - marks[1];
    assert!((marks[2] - marks[3] - gap).abs() < 1e-6, "{marks:?}");
}

#[test]
fn inspecting_a_log_axis_says_so() {
    let kind = |scale: &str| value_axis(&curved(POWERS, scale, "{}"));
    let log = kind(r#"{"type":"log"}"#);
    assert_eq!(log["kind"], "logarithmic", "{log}");
    assert!(log["step"].is_null(), "{log}");
    assert_eq!(kind(r#"{"type":"sqrt"}"#)["kind"], "linear");
}

#[test]
fn clamped_log_scales_take_any_number() {
    let values = r#"[{"a":"A","b":0},{"a":"B","b":10},{"a":"C","b":-5},{"a":"D","b":1000}]"#;
    let scale = r#"{"type":"log","domain":[1,100],"clamp":true}"#;
    let marks = centers_y(&curved(values, scale, "{}"));
    let offsets: Vec<f64> = marks.iter().map(|y| marks[0] - y).collect();
    for (offset, expected) in offsets.iter().zip([0.0, 100.0, 0.0, 200.0]) {
        assert!((offset - expected).abs() < 1e-6, "{offsets:?}");
    }
    // Stacked bars start at zero, which is clamped to the end next to it.
    parse_both(&bars(scale));
    // Half a domain is not enough.
    let half = curved(values, r#"{"type":"log","domainMin":1,"clamp":true}"#, "{}");
    assert!(vegalite::parse(&half, false).is_err());
}

#[test]
fn views_that_share_a_log_scale_stay_on_one_side_of_zero() {
    let composed = |resolve: &str| {
        let view = |field: &str| {
            format!(
                r#"{{"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"{field}","type":"quantitative","scale":{{"type":"log"}}}}}}}}"#
            )
        };
        format!(
            r#"{{"data":{{"values":[{{"a":"A","b":5,"c":-5}},{{"a":"B","b":50,"c":-50}}]}},"vconcat":[{},{}],"resolve":{{"scale":{{"y":"{resolve}"}}}}}}"#,
            view("b"),
            view("c")
        )
    };
    parse_both(&composed("independent"));
    for strict in [false, true] {
        let error = vegalite::parse(&composed("shared"), strict).unwrap_err();
        assert!(error.contains("above zero"), "{error}");
    }
}

#[test]
fn powers_of_a_base_round_as_in_d3() {
    // ln 125 / ln 5 is a hair above 3 in JavaScript, so d3 rounds it up to 4.
    let y = value_axis(&curved(
        r#"[{"a":"A","b":25},{"a":"B","b":125}]"#,
        r#"{"type":"log","base":5}"#,
        "{}",
    ));
    assert_eq!(
        (y["min"].as_f64(), y["max"].as_f64()),
        (Some(25.0), Some(625.0))
    );
}

#[test]
fn single_values_keep_their_place_on_a_log_scale_in_layers() {
    for value in ["-1", "7"] {
        let values = format!(r#"[{{"a":"A","b":{value}}}]"#);
        let single = curved(&values, r#"{"type":"log"}"#, "{}");
        let view = r#"{"mark":"point","encoding":{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":{"type":"log"}}}}"#;
        let layered = format!(
            r#"{{"width":300,"height":200,"data":{{"values":{values}}},"layer":[{view}]}}"#
        );
        assert_eq!(centers_y(&single), centers_y(&layered), "{value}");
    }
}

#[test]
fn tiny_log_domains_have_log_ticks() {
    let y = value_axis(&curved(
        r#"[{"a":"A","b":1e-200},{"a":"B","b":1e-180}]"#,
        r#"{"type":"log","nice":false}"#,
        "{}",
    ));
    let ticks = y["ticks"].as_array().unwrap();
    assert!(ticks[0].as_f64().unwrap() < 1e-198, "{y}");
}

#[test]
fn subnormal_numbers_keep_their_place_on_a_log_scale() {
    for sign in ["", "-"] {
        let values = format!(
            r#"[{{"a":"A","b":{sign}1e-310}},{{"a":"B","b":{sign}1e-309}},{{"a":"C","b":{sign}1e-308}}]"#
        );
        let marks = centers_y(&curved(&values, r#"{"type":"log","nice":false}"#, "{}"));
        for pair in marks.windows(2) {
            assert!(
                ((pair[0] - pair[1]).abs() - 100.0).abs() < 1e-6,
                "{marks:?}"
            );
        }
    }
}

#[test]
fn layers_merge_their_log_scales_before_the_domain_is_checked() {
    let layered = |second: &str| {
        let view = |scale: &str| {
            format!(
                r#"{{"mark":"point","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","type":"quantitative","scale":{scale}}}}}}}"#
            )
        };
        format!(
            r#"{{"data":{{"values":[{{"a":"A","b":0}},{{"a":"B","b":50}}]}},"layer":[{},{}]}}"#,
            view(r#"{"type":"log","domain":[1,100]}"#),
            view(second)
        )
    };
    parse_both(&layered(r#"{"type":"log","clamp":true}"#));
    let error = vegalite::parse(&layered(r#"{"type":"log"}"#), false).unwrap_err();
    assert!(error.contains("above zero"), "{error}");
}

#[test]
fn log_axes_limit_their_ticks() {
    let y = value_axis(&curved(
        r#"[{"a":"A","b":1e-307},{"a":"B","b":1e307}]"#,
        r#"{"type":"log","base":100}"#,
        r#"{"tickCount":1000}"#,
    ));
    let count = y["ticks"].as_array().unwrap().len();
    assert!((100..=2000).contains(&count), "{count}");
}
