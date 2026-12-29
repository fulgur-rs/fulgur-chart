//! Chart.js strokes keep the canvas 2D `miterLimit` of 10, where SVG defaults to 4.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
#[cfg(feature = "vegalite")]
use fulgur_chart::frontend::vegalite;
use fulgur_chart::layout::build_scene;
use fulgur_chart::raster_direct::{render_chart_to_png_default, scene_to_png};
use fulgur_chart::render::render_chart;
use fulgur_chart::text::TextMeasurer;

/// A zigzag line whose corners are about 21° sharp: their miters are ~5.4 widths long,
/// past the SVG limit 4 but within the canvas 10.
fn zigzag(points: usize, width: f64) -> String {
    let labels = (0..points)
        .map(|i| format!("\"{i}\""))
        .collect::<Vec<_>>()
        .join(",");
    let data = (0..points)
        .map(|i| if i % 2 == 0 { "0" } else { "100" })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r##"{{"type":"line","data":{{"labels":[{labels}],"datasets":[{{"data":[{data}],"borderWidth":{width},"borderColor":"#36a2eb","pointRadius":0}}]}},"options":{{"scales":{{"y":{{"min":-20,"max":140}}}}}}}}"##
    )
}

#[test]
fn sharp_chartjs_line_joins_keep_the_canvas_miter_limit_in_svg() {
    let spec = chartjs::parse(&zigzag(20, 8.0), false).unwrap();
    let svg = render_chart(&spec);
    let polyline = svg
        .split('<')
        .find(|element| element.starts_with("polyline") && element.contains("#36a2eb"))
        .expect("dataset line");
    assert!(polyline.contains(r#"stroke-miterlimit="10""#), "{polyline}");
    assert_eq!(svg.matches("stroke-miterlimit").count(), 1, "{svg}");
}

#[test]
fn gentle_chartjs_line_joins_stay_byte_identical() {
    // Wider corners have miters under 4 widths long: a miter under either limit.
    let spec = chartjs::parse(&zigzag(8, 8.0), false).unwrap();
    assert!(!render_chart(&spec).contains("stroke-miterlimit"));
}

#[cfg(feature = "vegalite")]
#[test]
fn vega_lite_strokes_keep_the_svg_miter_limit() {
    let spec = vegalite::parse(
        r#"{"mark":"line","width":400,"height":300,
            "data":{"values":[{"x":0,"y":0},{"x":1,"y":100},{"x":2,"y":0},{"x":3,"y":100},{"x":4,"y":0}]},
            "encoding":{"x":{"field":"x","type":"quantitative","scale":{"domain":[0,30]}},
                        "y":{"field":"y","type":"quantitative"}}}"#,
        false,
    )
    .unwrap();
    assert!(!render_chart(&spec).contains("stroke-miterlimit"));
}

#[test]
fn chartjs_pngs_draw_sharp_joins_with_the_canvas_miter_limit() {
    let spec = chartjs::parse(&zigzag(20, 8.0), false).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    let svg_limit = scene_to_png(&build_scene(&spec, &measurer), 1.0, DEFAULT_FONT).unwrap();
    let canvas_limit = render_chart_to_png_default(&spec, 1.0).unwrap();
    assert!(svg_limit != canvas_limit);

    let gentle = chartjs::parse(&zigzag(8, 8.0), false).unwrap();
    let a = scene_to_png(&build_scene(&gentle, &measurer), 1.0, DEFAULT_FONT).unwrap();
    let b = render_chart_to_png_default(&gentle, 1.0).unwrap();
    assert!(a == b);
}
