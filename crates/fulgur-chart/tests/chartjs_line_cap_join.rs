//! Chart.js `borderCapStyle` / `borderJoinStyle` on dataset lines.

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
use fulgur_chart::ir::{LineCap, LineJoin};
use fulgur_chart::layout::build_scene;
use fulgur_chart::raster_direct::render_chart_to_png_default;
use fulgur_chart::render::render_chart;
use fulgur_chart::scene::Prim;
use fulgur_chart::text::TextMeasurer;

fn line(options: &str) -> String {
    format!(
        r#"{{"type":"line","data":{{"labels":["a","b","c"],"datasets":[{{"data":[1,3,1],"borderWidth":10{options}}}]}}}}"#
    )
}

fn stroke_styles(json: &str) -> Vec<(LineCap, LineJoin, usize)> {
    let spec = chartjs::parse(json, true).unwrap();
    let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
    build_scene(&spec, &measurer)
        .items
        .iter()
        .filter_map(|item| match item {
            Prim::StrokeStyle {
                cap,
                join,
                children,
            } => Some((*cap, *join, children.len())),
            _ => None,
        })
        .collect()
}

#[test]
fn default_lines_keep_butt_caps_and_miter_joins() {
    assert!(stroke_styles(&line("")).is_empty());
    assert!(
        stroke_styles(&line(
            r#","borderCapStyle":"butt","borderJoinStyle":"miter""#
        ))
        .is_empty()
    );
    let svg = render_chart(&chartjs::parse(&line(""), true).unwrap());
    assert!(!svg.contains("stroke-linecap"), "{svg}");
}

#[test]
fn cap_and_join_wrap_the_dataset_line() {
    assert_eq!(
        stroke_styles(&line(
            r#","borderCapStyle":"round","borderJoinStyle":"bevel""#
        )),
        vec![(LineCap::Round, LineJoin::Bevel, 1)]
    );
    assert_eq!(
        stroke_styles(&line(r#","borderCapStyle":"square""#)),
        vec![(LineCap::Square, LineJoin::Miter, 1)]
    );
    let svg = render_chart(&chartjs::parse(&line(r#","borderJoinStyle":"round""#), true).unwrap());
    assert!(
        svg.contains(r#"<g stroke-linecap="butt" stroke-linejoin="round"><polyline"#),
        "{svg}"
    );
}

#[test]
fn round_caps_change_the_raster_output() {
    let plain = render_chart_to_png_default(&chartjs::parse(&line(""), true).unwrap(), 1.0);
    let round = render_chart_to_png_default(
        &chartjs::parse(&line(r#","borderCapStyle":"round""#), true).unwrap(),
        1.0,
    );
    assert_ne!(plain.unwrap(), round.unwrap());
}

#[test]
fn scatter_and_mixed_lines_take_the_styles() {
    let scatter = r#"{"type":"scatter","data":{"datasets":[{"showLine":true,"borderJoinStyle":"round",
        "data":[{"x":1,"y":1},{"x":2,"y":3},{"x":3,"y":1}]}]}}"#;
    assert_eq!(
        stroke_styles(scatter),
        vec![(LineCap::Butt, LineJoin::Round, 1)]
    );
    let mixed = r#"{"type":"bar","data":{"labels":["a","b","c"],"datasets":[{"data":[1,2,3]},
        {"type":"line","borderCapStyle":"round","data":[3,1,2]}]}}"#;
    assert_eq!(
        stroke_styles(mixed),
        vec![(LineCap::Round, LineJoin::Miter, 1)]
    );
    let horizontal = r#"{"type":"line","data":{"labels":["a","b","c"],"datasets":[
        {"borderCapStyle":"square","data":[3,1,2]}]},"options":{"indexAxis":"y"}}"#;
    assert_eq!(
        stroke_styles(horizontal),
        vec![(LineCap::Square, LineJoin::Miter, 1)]
    );
}

#[test]
fn invalid_values_error_only_in_strict_mode() {
    for (option, key) in [
        (r#","borderCapStyle":"rounded""#, "borderCapStyle"),
        (r#","borderJoinStyle":1"#, "borderJoinStyle"),
    ] {
        let json = line(option);
        let err = chartjs::parse(&json, true).unwrap_err().to_string();
        assert!(err.contains(key), "{err}");
        let spec = chartjs::parse(&json, false).unwrap();
        let measurer = TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = build_scene(&spec, &measurer);
        assert!(
            !scene
                .items
                .iter()
                .any(|item| matches!(item, Prim::StrokeStyle { .. })),
            "the canvas ignores {option}"
        );
    }
}

#[test]
fn bar_datasets_reject_the_styles_in_strict_mode_only() {
    let json = r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"borderCapStyle":"round"}]}}"#;
    assert!(chartjs::parse(json, true).is_err());
    chartjs::parse(json, false).unwrap();
}
