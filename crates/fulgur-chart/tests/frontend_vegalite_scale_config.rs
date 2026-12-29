//! Vega-Lite `config.scale`, the defaults of position scales, and `sort: "descending"` on
//! continuous ones.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::ChartSpec;

const DATA: &str = r#"{"values":[{"a":"A","b":28,"q":4,"t":"2024-01-05","g":"u"},{"a":"B","b":55,"q":9,"t":"2024-03-01","g":"v"},{"a":"C","b":91,"q":13,"t":"2024-04-20","g":"u"}]}"#;
const A: &str = r#""field":"a","type":"nominal""#;
const B: &str = r#""field":"b","type":"quantitative""#;
const Q: &str = r#""field":"q","type":"quantitative""#;
const T: &str = r#""field":"t","type":"temporal""#;

fn parse_both(json: &str) -> ChartSpec {
    let lenient = vegalite::parse(json, false).unwrap_or_else(|error| panic!("{json}: {error}"));
    let strict = vegalite::parse(json, true).unwrap_or_else(|error| panic!("{json}: {error}"));
    // Missing values (NaN) differ from themselves.
    let draw = fulgur_chart::render::render_chart;
    assert_eq!(draw(&lenient), draw(&strict));
    strict
}

fn svg(json: &str) -> String {
    fulgur_chart::render::render_chart(&parse_both(json))
}

fn view(mark: &str, x: &str, y: &str, more: &str) -> String {
    format!(r#"{{"mark":"{mark}","data":{DATA},"encoding":{{"x":{{{x}}},"y":{{{y}}}{more}}}}}"#)
}

fn with_config(spec: &str, scale: &str) -> String {
    let open = spec.strip_suffix('}').unwrap();
    format!(r#"{open},"config":{{"scale":{scale}}}}}"#)
}

/// A mark draws the same with `config` as with `scale` on its x channel.
#[track_caller]
fn assert_x(mark: &str, x: &str, config: &str, scale: &str) {
    assert_same(
        &with_config(&view(mark, x, B, ""), config),
        &view(mark, &format!(r#"{x},"scale":{scale}"#), B, ""),
    );
}

#[track_caller]
fn assert_same(one: &str, other: &str) {
    assert_eq!(svg(one), svg(other), "{one}\n{other}");
}

fn width(json: &str) -> f64 {
    parse_both(json).width
}

#[test]
fn band_paddings_follow_the_mark() {
    assert_x(
        "bar",
        A,
        r#"{"barBandPaddingInner":0.4}"#,
        r#"{"paddingInner":0.4}"#,
    );
    assert_x(
        "tick",
        A,
        r#"{"tickBandPaddingInner":0}"#,
        r#"{"paddingInner":0}"#,
    );
    // The one for all marks goes first, and half of it is around the bands.
    let both = r#"{"barBandPaddingInner":0.4,"bandPaddingInner":0.2}"#;
    assert_x("bar", A, both, r#"{"paddingInner":0.2,"paddingOuter":0.1}"#);
    let outer = r#"{"bandPaddingInner":0.2,"bandPaddingOuter":0.5}"#;
    assert_x(
        "bar",
        A,
        outer,
        r#"{"paddingInner":0.2,"paddingOuter":0.5}"#,
    );
    // Marks at points have no bands, and bars no points.
    assert_x("point", A, r#"{"bandPaddingInner":0.4}"#, "{}");
    assert_x(
        "bar",
        A,
        r#"{"pointPadding":2,"rectBandPaddingInner":0.4}"#,
        "{}",
    );
    assert_x("point", A, r#"{"pointPadding":1}"#, r#"{"padding":1}"#);
}

#[test]
fn band_paddings_size_the_view() {
    let bars = view("bar", A, B, "");
    assert_eq!(width(&bars), 60.0);
    assert_eq!(
        width(&with_config(&bars, r#"{"bandPaddingOuter":1}"#)),
        98.0
    );
    let points = with_config(&view("point", A, B, ""), r#"{"pointPadding":0}"#);
    assert_eq!(width(&points), 40.0);
}

#[test]
fn properties_of_the_channel_win() {
    let bars = |scale: &str| view("bar", &format!(r#"{A},"scale":{scale}"#), B, "");
    let config = r#"{"bandPaddingInner":0.5,"bandPaddingOuter":0.3,"xReverse":true}"#;
    assert_same(
        &with_config(&bars(r#"{"paddingInner":0.2,"reverse":false}"#), config),
        &bars(r#"{"paddingInner":0.2,"paddingOuter":0.3}"#),
    );
    // A `padding` takes the place of both.
    assert_same(
        &with_config(&bars(r#"{"padding":0.2,"reverse":false}"#), config),
        &bars(r#"{"padding":0.2}"#),
    );
}

#[test]
fn groups_of_an_offset_have_their_own_paddings() {
    let offset = r#","xOffset":{"field":"g","type":"nominal"}"#;
    let grouped = |scale: &str| view("bar", &format!(r#"{A},"scale":{scale}"#), B, offset);
    let config = r#"{"bandWithNestedOffsetPaddingInner":0.5,"bandWithNestedOffsetPaddingOuter":0.1,"bandPaddingInner":0}"#;
    let own = r#"{"paddingInner":0.5,"paddingOuter":0.1}"#;
    assert_same(&with_config(&grouped("{}"), config), &grouped(own));
}

#[test]
fn a_channel_left_out_takes_the_inner_padding() {
    let spec = format!(
        r#"{{"width":200,"height":100,"mark":"tick","data":{DATA},"encoding":{{"x":{{{Q}}}}}}}"#
    );
    assert_same(
        &spec,
        &with_config(&spec, r#"{"tickBandPaddingInner":0.25}"#),
    );
    let padded = with_config(&spec, r#"{"bandPaddingInner":0.5}"#);
    assert_ne!(svg(&spec), svg(&padded));
    let outer = r#"{"bandPaddingInner":0.5,"bandPaddingOuter":3,"xReverse":false}"#;
    assert_same(&padded, &with_config(&spec, outer));
}

#[test]
fn continuous_scales_take_padding_clamp_and_direction() {
    for x in [Q, T] {
        assert_x("point", x, r#"{"xReverse":true}"#, r#"{"reverse":true}"#);
        assert_x("line", x, r#"{"xReverse":true}"#, r#"{"reverse":true}"#);
    }
    assert_x("bar", A, r#"{"xReverse":true}"#, r#"{"reverse":true}"#);
    let padded = format!(r#"{Q},"scale":{{"padding":10}}"#);
    assert_same(
        &with_config(&view("point", Q, Q, ""), r#"{"continuousPadding":10}"#),
        &view("point", &padded, &padded, ""),
    );
    let narrow = r#""domain":[5,10]"#;
    assert_same(
        &with_config(
            &view("point", &format!(r#"{Q},"scale":{{{narrow}}}"#), B, ""),
            r#"{"clamp":true}"#,
        ),
        &view(
            "point",
            &format!(r#"{Q},"scale":{{{narrow},"clamp":true}}"#),
            B,
            "",
        ),
    );
}

#[test]
fn zero_is_off_except_under_bars_and_areas() {
    let off = r#"{"zero":false}"#;
    let y = format!(r#"{B},"scale":{off}"#);
    for mark in ["point", "line", "tick"] {
        let own = view(mark, A, &y, "");
        assert_same(&with_config(&view(mark, A, B, ""), off), &own);
        assert_ne!(svg(&view(mark, A, B, "")), svg(&own));
    }
    for mark in ["bar", "area"] {
        let spec = view(mark, A, B, "");
        assert_same(&with_config(&spec, off), &spec);
    }
    // A bar between two values need not reach zero.
    let ranged = r#","y2":{"field":"q"}"#;
    assert_same(
        &with_config(&view("bar", A, B, ranged), off),
        &view("bar", A, &y, ranged),
    );
}

#[test]
fn descending_turns_a_continuous_scale() {
    for mark in ["point", "line", "area", "tick"] {
        for x in [Q, T] {
            let (sorted, reversed) = (
                view(mark, &format!(r#"{x},"sort":"descending""#), B, ""),
                view(mark, &format!(r#"{x},"scale":{{"reverse":true}}"#), B, ""),
            );
            assert_same(&sorted, &reversed);
            // Both together cancel each other out.
            assert_same(
                &with_config(&sorted, r#"{"xReverse":true}"#),
                &view(mark, x, B, ""),
            );
        }
    }
    let sorted = format!(r#"{B},"sort":"descending""#);
    let reversed = format!(r#"{B},"scale":{{"reverse":true}}"#);
    assert_same(&view("bar", A, &sorted, ""), &view("bar", A, &reversed, ""));
    let kept = format!(r#"{sorted},"scale":{{"reverse":false}}"#);
    assert_same(&view("bar", A, &kept, ""), &view("bar", A, B, ""));
}

#[test]
fn views_that_share_a_scale_prefer_explicit_properties() {
    let layers = |first: &str, second: &str| {
        format!(
            r#"{{"data":{DATA},"layer":[{{"mark":"bar","encoding":{{"x":{{{A}{first}}},"y":{{{B}}}}}}},{{"mark":"point","encoding":{{"x":{{{A}{second}}},"y":{{{B}}}}}}}]}}"#
        )
    };
    let own = r#","scale":{"paddingInner":0.3,"paddingOuter":0.4}"#;
    assert_same(
        &with_config(&layers("", own), r#"{"bandPaddingInner":0.6}"#),
        &layers("", own),
    );
    assert_same(
        &with_config(&layers("", ""), r#"{"bandPaddingInner":0.6}"#),
        &layers(r#","scale":{"paddingInner":0.6}"#, ""),
    );
    let paired = |x: &str| {
        format!(
            r#"{{"data":{DATA},"layer":[{{"mark":"line","encoding":{{"x":{{{T}}},"y":{{{B}}}}}}},{{"mark":"point","encoding":{{"x":{{{T}{x}}},"y":{{{B}}}}}}}]}}"#
        )
    };
    let explicit = paired(r#","scale":{"reverse":false}"#);
    assert_same(&with_config(&explicit, r#"{"xReverse":true}"#), &explicit);
}

#[test]
fn ticks_of_a_wide_binned_scale_stay_at_the_bins() {
    let x = format!(r#"{Q},"bin":true,"scale":{{"domain":[-7,29]}}"#);
    let wide = svg(&format!(
        r#"{{"mark":"bar","data":{DATA},"encoding":{{"x":{{{x}}},"y":{{"aggregate":"count"}}}}}}"#
    ));
    assert!(wide.contains(">4<") && wide.contains(">12<"));
    assert!(!wide.contains(">2<") && !wide.contains(">14<"));
}

#[test]
fn what_config_scale_cannot_do_is_an_error() {
    let points = view("point", Q, B, "");
    for (config, message) in [
        (
            r#"{"bandPaddingInner":-1}"#,
            "bandPaddingInner must be from 0",
        ),
        (
            r#"{"bandPaddingInner":"1"}"#,
            "bandPaddingInner must be from 0",
        ),
        (r#"{"zero":1}"#, "config.scale.zero must be a boolean"),
        ("3", "config.scale must be an object"),
    ] {
        let error = vegalite::parse(&with_config(&points, config), false).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
    for config in [r#"{"quantileCount":3}"#, r#"{"round":true}"#] {
        let spec = with_config(&points, config);
        assert!(vegalite::parse(&spec, false).is_ok());
        let error = vegalite::parse(&spec, true).unwrap_err();
        assert!(error.contains("config.scale."), "{error}");
    }
    let narrow = view(
        "point",
        &format!(r#"{T},"scale":{{"domain":["2024-02-01","2024-03-01"]}}"#),
        B,
        "",
    );
    let error = vegalite::parse(&with_config(&narrow, r#"{"clamp":true}"#), false).unwrap_err();
    assert!(error.contains("config.scale.clamp"), "{error}");
}

/// The bins of a facet come from all of its records, so each part has every tick.
#[test]
fn parts_of_a_facet_with_scales_of_their_own_know_all_bins() {
    let ticks = |scale: &str| {
        let json = format!(
            r#"{{"mark":"bar","data":{{"values":[{{"v":10,"g":"u"}},{{"v":20,"g":"u"}},{{"v":32,"g":"v"}},{{"v":79,"g":"v"}}]}},"encoding":{{"x":{{"field":"v","type":"quantitative","bin":true{scale}}},"y":{{"aggregate":"count"}},"column":{{"field":"g","type":"nominal"}}}},"resolve":{{"scale":{{"x":"independent"}}}}}}"#
        );
        let svg = svg(&json);
        ["10", "20", "30", "40", "50", "60", "70", "80"]
            .map(|label| svg.matches(&format!(">{label}</text>")).count())
    };
    assert_eq!(ticks(""), [2; 8]);
    assert_eq!(ticks(r#","scale":{"domainMin":0}"#), [2; 8]);
    assert_eq!(
        ticks(r#","scale":{"domain":[20,50]}"#),
        [0, 2, 2, 2, 2, 0, 0, 0]
    );
}

#[test]
fn clamp_reaches_the_scales_of_sizes_and_opacities() {
    for channel in ["size", "opacity"] {
        let sized = |more: &str| {
            let scale = format!(r#","{channel}":{{{B},"scale":{{"domain":[30,60]{more}}}}}"#);
            view("circle", Q, B, &scale)
        };
        let clamped = sized(r#","clamp":true"#);
        assert_ne!(svg(&sized("")), svg(&clamped));
        assert_same(&with_config(&sized(""), r#"{"clamp":true}"#), &clamped);
        let free = sized(r#","clamp":false"#);
        assert_same(&with_config(&free, r#"{"clamp":true}"#), &sized(""));
    }
}

#[test]
fn descending_turns_the_scales_of_text() {
    let text = r#","text":{"field":"a","type":"nominal"}"#;
    let turned = |channel: &str| format!(r#"{channel},"sort":"descending""#);
    let reversed = |channel: &str| format!(r#"{channel},"scale":{{"reverse":true}}"#);
    assert_same(
        &view("text", &turned(Q), &turned(B), text),
        &view("text", &reversed(Q), &reversed(B), text),
    );
}

#[test]
fn config_sets_the_ranges_of_sizes_opacities_and_widths() {
    for (mark, channel, config, scale) in [
        (
            "circle",
            "opacity",
            r#"{"minOpacity":0.1,"maxOpacity":1}"#,
            r#"{"rangeMin":0.1,"rangeMax":1}"#,
        ),
        (
            "point",
            "size",
            r#"{"minSize":50,"maxSize":900,"minBandSize":7}"#,
            r#"{"range":[50,900]}"#,
        ),
        ("point", "size", r#"{"maxSize":900}"#, r#"{"rangeMax":900}"#),
        ("square", "size", r#"{"maxSize":0}"#, "{}"),
        (
            "point",
            "strokeWidth",
            r#"{"minStrokeWidth":2,"maxStrokeWidth":9}"#,
            r#"{"range":[2,9]}"#,
        ),
        (
            "trail",
            "size",
            r#"{"minStrokeWidth":2,"maxStrokeWidth":9,"minSize":50}"#,
            r#"{"range":[2,9]}"#,
        ),
    ] {
        let spec = |scale: &str| {
            let more = format!(r#","{channel}":{{{B},"scale":{scale}}}"#);
            view(mark, Q, B, &more)
        };
        let plain = view(mark, Q, B, &format!(r#","{channel}":{{{B}}}"#));
        assert_same(&with_config(&plain, config), &spec(scale));
        // The scale of the channel wins.
        assert_same(
            &with_config(&spec(r#"{"range":[1,3]}"#), config),
            &spec(r#"{"range":[1,3]}"#),
        );
    }
    // The lines of a category take widths from the first to the last one, evenly spaced.
    let widths = |config: &str| {
        let lines = view("line", Q, B, &format!(r#","strokeWidth":{{{A}}}"#));
        let chart = vegalite::parse(&with_config(&lines, config), true).unwrap();
        let widths: Vec<_> = chart.series.iter().map(|line| line.stroke_width).collect();
        let legend = chart.legend_options.legend_strokes.unwrap();
        assert_eq!(
            widths,
            legend.iter().map(|line| line.width).collect::<Vec<_>>()
        );
        (widths[0], *widths.last().unwrap())
    };
    assert_eq!(
        widths(r#"{"minStrokeWidth":2,"maxStrokeWidth":9}"#),
        (2.0, 9.0)
    );
    assert_eq!(widths(r#"{"minStrokeWidth":2}"#), (2.0, 4.0));
    let spec = view("tick", A, B, &format!(r#","opacity":{{{B}}}"#));
    for strict in [false, true] {
        let error = vegalite::parse(&with_config(&spec, r#"{"minOpacity":0.1}"#), strict);
        assert!(error.unwrap_err().contains("tick marks"));
    }
    let error = vegalite::parse(&with_config(&spec, r#"{"maxOpacity":2}"#), false).unwrap_err();
    assert!(error.contains("config.scale.maxOpacity"), "{error}");
}
