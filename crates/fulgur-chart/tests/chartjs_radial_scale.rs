//! Chart.js `scales.r` (radialLinear) options on radar and polarArea charts.

use fulgur_chart::frontend::chartjs;
use fulgur_chart::guard::{InputLimits, validate_spec};
use fulgur_chart::ir::{Color, RadialScaleStyle};
use fulgur_chart::render::render_chart;

fn radar(r: &str) -> String {
    format!(
        r#"{{"type":"radar","data":{{"labels":["a","b","c","d"],"datasets":[{{"data":[10,40,25,30]}}]}},"options":{{"scales":{{"r":{r}}}}}}}"#
    )
}

fn style(json: &str) -> RadialScaleStyle {
    chartjs::parse(json, true)
        .unwrap()
        .radial_scale
        .expect("scales.r sets the radial scale style")
}

#[test]
fn defaults_follow_the_chart_kind() {
    let radar = chartjs::parse(&radar("{}"), true).unwrap();
    assert!(radar.radial_scale.as_ref().unwrap().angle_lines.display);
    let polar = style(
        r#"{"type":"polarArea","data":{"labels":["a","b"],"datasets":[{"data":[1,2]}]},"options":{"scales":{"r":{}}}}"#,
    );
    assert!(!polar.angle_lines.display);
    assert!(!polar.point_labels.display);
    assert!(polar.circular);
    // Without `scales.r` the layout uses the same kind defaults.
    let plain = chartjs::parse(
        r#"{"type":"radar","data":{"labels":["a"],"datasets":[{"data":[1]}]}}"#,
        true,
    )
    .unwrap();
    assert!(plain.radial_scale.is_none());
}

#[test]
fn options_are_read() {
    let s = style(&radar(
        r##"{"startAngle":30,"reverse":true,
        "angleLines":{"display":false,"color":"#0000ff","lineWidth":2},
        "grid":{"circular":true,"color":"#999999","lineWidth":3},
        "pointLabels":{"font":{"size":14,"family":"serif","weight":"bold"},"color":"#ff0000",
            "padding":10,"centerPointLabels":true,"backdropColor":"#ffeeaa","backdropPadding":4},
        "ticks":{"stepSize":25,"color":"#008800","font":{"size":9},"backdropColor":"#ffff00",
            "backdropPadding":3,"maxTicksLimit":5}}"##,
    ));
    assert_eq!(s.start_angle, 30.0);
    assert!(s.reverse);
    assert!(!s.angle_lines.display);
    assert_eq!(s.angle_lines.line_width, 2.0);
    assert!(s.circular);
    assert_eq!(s.grid.line_width, 3.0);
    assert_eq!(s.point_labels.font_size, 14.0);
    assert_eq!(s.point_labels.font_family.as_deref(), Some("serif"));
    assert_eq!(s.point_labels.font_weight.as_deref(), Some("bold"));
    assert_eq!(s.point_labels.padding, 10.0);
    assert!(s.point_labels.centered);
    assert_eq!(s.point_labels.backdrop_padding, 4.0);
    assert_eq!(s.ticks.step_size, Some(25.0));
    assert_eq!(s.ticks.max_ticks_limit, Some(5));
    assert_eq!(s.ticks.label_font_size, Some(9.0));
    assert_eq!(
        s.tick_backdrop,
        Some(Color {
            r: 255,
            g: 255,
            b: 0,
            a: 1.0
        })
    );
    assert_eq!(s.tick_backdrop_padding, 3.0);
}

#[test]
fn tick_backdrop_and_labels_can_be_turned_off() {
    let s = style(&radar(r#"{"ticks":{"showLabelBackdrop":false}}"#));
    assert!(s.tick_backdrop.is_none());
    let svg =
        render_chart(&chartjs::parse(&radar(r#"{"ticks":{"display":false}}"#), true).unwrap());
    // Default tick labels sit on white backdrops; none are drawn without labels.
    assert!(!svg.contains(r#"fill-opacity="0.75""#), "{svg}");
}

#[test]
fn hidden_scale_draws_no_grid_or_labels() {
    let svg = render_chart(&chartjs::parse(&radar(r#"{"display":false}"#), true).unwrap());
    assert!(!svg.contains(">a</text>"));
    assert!(!svg.contains(r##"stroke="#e0e0e0""##), "{svg}");
}

#[test]
fn circular_grid_draws_arcs_and_point_label_backdrops() {
    let svg = render_chart(
        &chartjs::parse(
            &radar(r##"{"grid":{"circular":true},"pointLabels":{"backdropColor":"#ffeeaa"}}"##),
            true,
        )
        .unwrap(),
    );
    assert!(svg.contains(r##"fill="none" stroke="#e0e0e0""##));
    assert!(svg.contains(" A "));
    assert!(svg.contains("#ffeeaa"));
}

#[test]
fn start_angle_rotates_the_tick_labels() {
    let svg = render_chart(&chartjs::parse(&radar(r#"{"startAngle":45}"#), true).unwrap());
    assert!(svg.contains("rotate(45"), "{svg}");
}

#[test]
fn strict_rejects_unknown_nested_keys_and_bad_colors() {
    for r in [
        r#"{"ticks":{"mirror":true}}"#,
        r#"{"pointLabels":{"callback":1}}"#,
        r#"{"grid":{"tickLength":3}}"#,
        r#"{"angleLines":{"borderDash":[2]}}"#,
        r#"{"angleLines":5}"#,
        r#"{"ticks":{"color":"nope"}}"#,
        r#"{"startAngle":"10"}"#,
        r#"{"title":{}}"#,
    ] {
        assert!(chartjs::parse(&radar(r), true).is_err(), "{r}");
    }
    // Lenient parsing still renders.
    chartjs::parse(&radar(r#"{"ticks":{"mirror":true}}"#), false).unwrap();
}

#[test]
fn guard_limits_radial_numbers_and_fonts() {
    let limits = InputLimits::default();
    for r in [
        r#"{"pointLabels":{"font":{"size":1e9}}}"#,
        r#"{"ticks":{"backdropPadding":1e12}}"#,
        r#"{"grid":{"lineWidth":1e12}}"#,
    ] {
        let spec = chartjs::parse(&radar(r), false).unwrap();
        assert!(validate_spec(&spec, &limits).is_err(), "{r}");
    }
    let family = "f".repeat(limits.max_label_bytes + 1);
    let spec = chartjs::parse(
        &radar(&format!(
            r#"{{"pointLabels":{{"font":{{"family":"{family}"}}}}}}"#
        )),
        false,
    )
    .unwrap();
    assert!(validate_spec(&spec, &limits).is_err());
    let spec = chartjs::parse(&radar(r#"{"ticks":{"stepSize":5}}"#), true).unwrap();
    validate_spec(&spec, &limits).unwrap();
}

#[test]
fn schema_lists_the_radial_options() {
    let schema = serde_json::to_string(&schemars::schema_for!(
        fulgur_chart::schema::chartjs::ChartJsSpec
    ))
    .unwrap();
    for key in [
        "startAngle",
        "angleLines",
        "pointLabels",
        "centerPointLabels",
        "showLabelBackdrop",
        "circular",
    ] {
        assert!(schema.contains(key), "{key}");
    }
}

#[test]
fn start_angle_is_taken_modulo_a_full_turn() {
    // Chart.js normalizes every index angle, so any finite start angle is valid.
    let limits = InputLimits::default();
    for (angle, expected) in [(-1e5, 80.0), (390.0, 30.0), (-30.0, 330.0)] {
        let spec = chartjs::parse(&radar(&format!(r#"{{"startAngle":{angle}}}"#)), false).unwrap();
        let start = spec.radial_scale.as_ref().unwrap().start_angle;
        assert!((start - expected).abs() < 1e-9, "{angle}: {start}");
        validate_spec(&spec, &limits).unwrap();
    }
}

#[test]
fn lenient_mode_keeps_the_domain_beside_unreadable_style_values() {
    // Valid Chart.js values fulgur does not read (scriptable arrays, `display: "auto"`,
    // padding objects, string font sizes) drop only themselves.
    for extra in [
        r#""grid":{"color":["red","blue"],"lineWidth":3}"#,
        r#""pointLabels":{"display":"auto"}"#,
        r#""ticks":{"backdropPadding":{"x":4,"y":2}}"#,
        r#""ticks":{"count":-1}"#,
        r#""pointLabels":{"font":{"size":"14"}}"#,
    ] {
        let spec = chartjs::parse(&radar(&format!(r#"{{"min":0,"max":200,{extra}}}"#)), false)
            .unwrap_or_else(|e| panic!("{extra}: {e}"));
        let axis = spec
            .radial_axis
            .as_ref()
            .unwrap_or_else(|| panic!("{extra}"));
        assert_eq!((axis.min, axis.max), (Some(0.0), Some(200.0)), "{extra}");
    }
    let spec = chartjs::parse(
        &radar(r#"{"grid":{"color":["red","blue"],"lineWidth":3}}"#),
        false,
    )
    .unwrap();
    assert_eq!(spec.radial_scale.as_ref().unwrap().grid.line_width, 3.0);
    // Strict mode still reports the bad value.
    assert!(chartjs::parse(&radar(r#"{"pointLabels":{"display":"auto"}}"#), true).is_err());
}

#[test]
fn angle_lines_do_not_take_the_grid_color() {
    // Chart.js routes `angleLines.color` to `borderColor`: `grid.color` colors only the
    // rings.
    let svg =
        render_chart(&chartjs::parse(&radar(r##"{"grid":{"color":"#ff0000"}}"##), true).unwrap());
    assert!(svg.contains("#ff0000"), "rings take grid.color");
    assert_eq!(svg.matches("<line").count(), 4, "one angle line per label");
    for line in svg.split("<line").skip(1) {
        let tag = line.split('>').next().unwrap();
        assert!(
            !tag.contains("#ff0000"),
            "angle line took grid.color: {tag}"
        );
    }
}

#[test]
fn a_single_tick_keeps_the_data_geometry() {
    // `ticks.count: 1` leaves one tick; Chart.js keeps the 0..40 range, so the vertices
    // stay apart instead of collapsing on the center.
    let svg = render_chart(
        &chartjs::parse(&radar(r#"{"min":0,"max":40,"ticks":{"count":1}}"#), true).unwrap(),
    );
    let polygon = svg
        .split("<path")
        .find(|p| p.contains("fill-opacity") || p.contains("rgba"))
        .unwrap_or_else(|| panic!("dataset path missing: {svg}"));
    let d = polygon
        .split("d=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let points: Vec<&str> = d
        .split(['M', 'L', 'Z'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    assert!(points.len() >= 4, "{d}");
    assert!(
        points.windows(2).any(|w| w[0] != w[1]),
        "vertices collapsed: {d}"
    );
}

#[test]
fn a_single_tick_keeps_the_unrounded_data_range() {
    // Chart.js 4.6.2, labels a..c, data [13, 37, 20], `ticks.count: 1`: the range stays
    // 13..37 (not rounded to 10..40), so `a` (the minimum) sits on the center and the
    // segment a→b points 120° from straight up (slope tan 30° in SVG coordinates).
    let spec = r#"{"type":"radar","data":{"labels":["a","b","c"],"datasets":[{"data":[13,37,20]}]},"options":{"plugins":{"legend":{"display":false}},"scales":{"r":{"ticks":{"count":1}}}}}"#;
    let svg = render_chart(&chartjs::parse(spec, true).unwrap());
    let d = svg
        .split("<path")
        .filter_map(|p| p.split("d=\"").nth(1))
        .map(|d| d.split('"').next().unwrap())
        .find(|d| d.matches('L').count() == 2)
        .unwrap_or_else(|| panic!("dataset path missing: {svg}"));
    let points: Vec<(f64, f64)> = d
        .split(['M', 'L', 'Z'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|p| {
            let mut it = p.split_whitespace().map(|v| v.parse::<f64>().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        })
        .collect();
    let (a, b) = (points[0], points[1]);
    let slope = (b.1 - a.1) / (b.0 - a.0);
    // 10..40 would give about 0.71.
    assert!((slope - 30f64.to_radians().tan()).abs() < 0.02, "{d}");
}

/// The text of every `<text>` element.
fn texts(svg: &str) -> Vec<String> {
    svg.split("<text")
        .skip(1)
        .map(|rest| {
            let body = &rest[rest.find('>').unwrap() + 1..];
            body[..body.find("</text>").unwrap()].to_string()
        })
        .collect()
}

// The tick labels use Chart.js `Ticks.formatters.numeric` (checked against Chart.js 4.6.2):
// en-US grouping, as many decimals as the tick spacing needs, and scientific notation past
// 1e15.
#[test]
fn tick_labels_use_the_chartjs_numeric_formatter() {
    let render = |kind: &str, data: &str| {
        texts(&render_chart(
            &chartjs::parse(
                &format!(
                    r#"{{"type":"{kind}","data":{{"labels":["a","b","c"],"datasets":[{{"data":{data}}}]}}}}"#
                ),
                false,
            )
            .unwrap(),
        ))
    };
    let labels = render("radar", "[12000,35000,28000]");
    assert!(labels.iter().any(|t| t == "35,000"), "{labels:?}");
    let labels = render("polarArea", "[1.5,2.25,0.75]");
    assert!(labels.iter().any(|t| t == "1.0"), "{labels:?}");
    // A reversed scale takes the spacing from its reversed ticks.
    let reversed = texts(&render_chart(
        &chartjs::parse(
            r#"{"type":"polarArea","data":{"labels":["a","b","c"],"datasets":[{"data":[1.5,2.25,0.75]}]},"options":{"scales":{"r":{"reverse":true}}}}"#,
            false,
        )
        .unwrap(),
    ));
    assert!(reversed.iter().any(|t| t == "1.0"), "{reversed:?}");
    let labels = render("radar", "[1e300,3e300,2e300]");
    assert!(labels.iter().any(|t| t == "3E300"), "{labels:?}");
    assert!(labels.iter().all(|t| t.len() < 20), "{labels:?}");
}
