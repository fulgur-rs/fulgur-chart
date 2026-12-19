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
    // An explicit domain turns Vega-Lite's default zero off.
    assert!(!chart.y_axis.begin_at_zero);
    assert!(chart.y_axis.ticks.omit_bound_ticks);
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
fn null_scales_change_nothing() {
    let plain = parse_both(&spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative"}}"#,
    ));
    let null = parse_both(&spec(
        "bar",
        r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","type":"quantitative","scale":null}}"#,
    ));
    assert_eq!(plain, null);
}

#[test]
fn unsupported_scales_are_rejected_in_both_modes() {
    let cases = [
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"reverse":true}}}"#,
        ),
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"type":"log"}}}"#,
        ),
        spec(
            "bar",
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"domain":[10,0]}}}"#,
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
        // Composed views do not apply position scales yet.
        format!(
            r#"{{"data":{DATA},"layer":[{{"mark":"bar","encoding":{{"x":{{"field":"a","type":"nominal"}},"y":{{"field":"b","scale":{{"domain":[0,100]}}}}}}}}]}}"#
        ),
        format!(
            r#"{{"data":{DATA},"encoding":{{"y":{{"field":"b","scale":{{"zero":false}}}}}},"layer":[{{"mark":"line","encoding":{{"x":{{"field":"a","type":"nominal"}}}}}}]}}"#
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
            r#"{"x":{"field":"a","type":"nominal"},"y":{"field":"b","scale":{"domainMin":0.5}}}"#,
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
    for scale in [
        r#"{"reverse":true}"#,
        r#"{"type":"log"}"#,
        r#"{"domain":[0]}"#,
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
