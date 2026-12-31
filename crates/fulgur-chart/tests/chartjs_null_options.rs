//! Chart.js option resolution stops at an explicit `null` (only `undefined` falls through to
//! the element defaults). A `null` border width or point radius draws like 0: the element
//! skips a falsy border width and a radius under 0.1.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::raster_direct::render_chart_to_png;
use fulgur_chart::render::render_chart;

fn svg(json: &str) -> String {
    render_chart(&chartjs::parse(json, false).unwrap())
}

/// The `stroke-width` of every `<polyline>` (the dataset lines).
fn polyline_widths(svg: &str) -> Vec<String> {
    svg.split("<polyline")
        .skip(1)
        .map(|rest| {
            let tag = &rest[..rest.find('>').unwrap()];
            let at = tag.find("stroke-width=\"").expect("stroke-width") + 14;
            tag[at..at + tag[at..].find('"').unwrap()].to_string()
        })
        .collect()
}

fn png(json: &str) -> Vec<u8> {
    render_chart_to_png(&chartjs::parse(json, false).unwrap(), 1.0, DEFAULT_FONT).unwrap()
}

#[test]
fn a_null_point_radius_draws_no_points() {
    let svg = svg(
        r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"data":[1,3,2],"pointRadius":null}]}}"#,
    );
    assert_eq!(svg.matches("<circle").count(), 0, "{svg}");
}

#[test]
fn null_border_widths_draw_no_line_and_no_point_outline() {
    let svg = svg(
        r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"data":[2,1,3],"borderWidth":null,"pointBorderWidth":null}]}}"#,
    );
    assert_eq!(polyline_widths(&svg), ["0"], "{svg}");
    // Three points, filled but not outlined.
    assert_eq!(svg.matches("<circle").count(), 3, "{svg}");
    for circle in svg.split("<circle").skip(1) {
        let circle = &circle[..circle.find('>').unwrap()];
        assert!(!circle.contains("stroke="), "{circle}");
    }
}

#[test]
fn null_element_defaults_stop_resolution() {
    let svg = svg(
        r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[{"data":[1,3,2]}]},
        "options":{"elements":{"point":{"radius":null},"line":{"borderWidth":null}}}}"#,
    );
    assert_eq!(svg.matches("<circle").count(), 0, "{svg}");
    assert_eq!(polyline_widths(&svg), ["0"], "{svg}");
    let svg = self::svg(
        r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":1},{"x":2,"y":3}]}]},
        "options":{"elements":{"point":{"radius":null}}}}"#,
    );
    assert_eq!(svg.matches("<circle").count(), 0, "{svg}");
}

#[test]
fn a_null_arc_border_width_draws_no_border() {
    let svg = svg(
        r#"{"type":"doughnut","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"borderWidth":null}]}}"#,
    );
    assert!(!svg.contains("stroke=\"#ffffff\""), "{svg}");
    assert_eq!(svg.matches(r#"stroke="none""#).count(), 2, "{svg}");
}

// tiny-skia strokes a width of 0 as a hairline; the PNG must draw nothing, like the SVG.
#[test]
fn a_zero_width_line_is_not_rasterized_as_a_hairline() {
    let spec = |line: &str| {
        format!(
            r#"{{"type":"line","options":{{"plugins":{{"legend":{{"display":false}}}}}},"data":{{"labels":["a","b","c"],"datasets":[{{"data":[1,3,2],"pointRadius":0,{line}}}]}}}}"#
        )
    };
    let hidden = png(&spec(r#""borderColor":"rgba(0,0,0,0)""#));
    assert_eq!(png(&spec(r#""borderWidth":null"#)), hidden);
    assert_eq!(png(&spec(r#""borderWidth":0"#)), hidden);
}
