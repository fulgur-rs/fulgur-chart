//! Vega-Lite `arc` mark geometry: innerRadius, outerRadius, padAngle and cornerRadius.

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaArcGeometry};
use fulgur_chart::render::render_chart;
use fulgur_chart::schema::VegaLiteSpec;

const ROWS: &str = r#"[{"c":"a","v":1},{"c":"b","v":2},{"c":"c","v":3}]"#;

fn spec(mark: &str) -> String {
    format!(
        r#"{{"data":{{"values":{ROWS}}},"mark":{mark},"encoding":{{
            "theta":{{"field":"v","type":"quantitative"}},"color":{{"field":"c","type":"nominal"}}}}}}"#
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

fn geometry(spec: &ChartSpec) -> VegaArcGeometry {
    match spec.kind {
        ChartKind::Pie {
            vega: Some(geometry),
            ..
        } => geometry,
        ref other => panic!("expected a Vega-Lite arc, got {other:?}"),
    }
}

/// The `d` attributes of the slice paths.
fn slice_paths(svg: &str) -> Vec<&str> {
    svg.split("<path d=\"")
        .skip(1)
        .map(|rest| &rest[..rest.find('"').expect("closing quote")])
        .collect()
}

/// The numbers of a path, with the centre subtracted from the coordinates, so they can be
/// compared with Vega's paths (which Vega translates to the centre).
fn centred_numbers(path: &str, cx: f64, cy: f64) -> Vec<f64> {
    let mut numbers = Vec::new();
    for segment in path.split(|c: char| c.is_ascii_alphabetic()) {
        let values: Vec<f64> = segment
            .split([',', ' '])
            .filter(|value| !value.is_empty())
            .map(|value| value.parse().expect("number"))
            .collect();
        // The last two numbers of every command are its end point.
        let point = values.len().saturating_sub(2);
        for (index, value) in values.iter().enumerate() {
            numbers.push(match index.checked_sub(point) {
                Some(0) => value - cx,
                Some(1) => value - cy,
                _ => *value,
            });
        }
    }
    numbers
}

fn numbers(path: &str) -> Vec<f64> {
    centred_numbers(path, 0.0, 0.0)
}

fn commands(path: &str) -> String {
    path.chars().filter(char::is_ascii_alphabetic).collect()
}

/// The raster backend draws the same slice paths (it only reads space-separated tokens).
fn assert_raster_draws_slices(spec: &ChartSpec) {
    use fulgur_chart::font::DEFAULT_FONT;
    use fulgur_chart::raster_direct::{render_chart_to_png, render_chart_to_webp};
    let png = render_chart_to_png(spec, 1.0, DEFAULT_FONT).expect("png");
    let webp = render_chart_to_webp(spec, 1.0, DEFAULT_FONT).expect("webp");
    // The image crate is built with WebP only; tiny-skia decodes the PNG.
    let png_rgba = tiny_skia::Pixmap::decode_png(&png)
        .expect("png")
        .data()
        .to_vec();
    let webp_rgba = image::load_from_memory_with_format(&webp, image::ImageFormat::WebP)
        .expect("webp")
        .to_rgba8()
        .into_raw();
    for (format, rgba) in [("png", png_rgba), ("webp", webp_rgba)] {
        let coloured = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 0 && !(pixel[0] > 240 && pixel[1] > 240 && pixel[2] > 240))
            .count();
        // The slices cover tens of thousands of pixels; the legend alone covers a few hundred.
        assert!(
            coloured > 20_000,
            "{format}: only {coloured} coloured pixels"
        );
    }
}

#[test]
fn plain_arcs_use_vega_radius_without_outlines() {
    let spec = parse_both(&spec(r#""arc""#));
    assert_eq!(geometry(&spec), VegaArcGeometry::default());
    let svg = render_chart(&spec);
    let paths = slice_paths(&svg);
    assert_eq!(paths.len(), 3);
    // The first slice starts at 12 o'clock. Its radius is half the smaller side of the
    // area left by the legend band, with no Chart.js 0.9 factor.
    let first = numbers(paths[0]);
    let radius = first[2];
    let (cx, cy) = (first[9], first[10]);
    assert!((first[7] - cx).abs() < 0.02, "{}", paths[0]);
    assert!((cy - first[8] - radius).abs() < 0.02, "{}", paths[0]);
    // Half the height of the 800x450 canvas left below the top legend band.
    assert!((radius - 204.0).abs() < 0.02, "radius {radius}");
    assert!(!svg.contains("stroke=\"#ffffff\""), "{svg}");
    assert_raster_draws_slices(&spec);
}

#[test]
fn donut_with_padding_and_corners_matches_vega() {
    let spec = parse_both(&spec(
        r#"{"type":"arc","innerRadius":50,"outerRadius":120,"padAngle":0.05,"cornerRadius":8}"#,
    ));
    assert_eq!(
        geometry(&spec),
        VegaArcGeometry {
            inner_radius: 50.0,
            outer_radius: Some(120.0),
            pad_angle: 0.05,
            corner_radius: 8.0,
        }
    );
    let svg = render_chart(&spec);
    let paths = slice_paths(&svg);
    // Vega 6 / Vega-Lite 6.5 scenegraph paths of the same spec, relative to the centre.
    let expected = [
        "M94.879,-58.531A8,8,0,0,0,97.371,-70.135A120,120,0,0,0,12.053,-119.393A8,8,0,0,0,3.25,-111.434L3.25,-56.899A8,8,0,0,0,9.698,-49.05A50,50,0,0,1,37.63,-32.924A8,8,0,0,0,47.651,-31.264Z",
        "M3.25,111.434A8,8,0,0,0,12.053,119.393A120,120,0,0,0,109.424,-49.258A8,8,0,0,0,98.129,-52.903L50.9,-25.635A8,8,0,0,0,47.328,-16.127A50,50,0,0,1,9.698,49.05A8,8,0,0,0,3.25,56.899Z",
        "M-3.25,-111.434A8,8,0,0,0,-12.053,-119.393A120,120,0,0,0,-12.053,119.393A8,8,0,0,0,-3.25,111.434L-3.25,56.899A8,8,0,0,0,-9.698,49.05A50,50,0,0,1,-9.698,-49.05A8,8,0,0,0,-3.25,-56.899Z",
    ];
    assert_eq!(paths.len(), expected.len());
    // Locate the centre from the start point of the last slice.
    let start = numbers(paths[2]);
    let cx = (start[0] + 3.25).round();
    let cy = (start[1] + 111.434).round();
    for (path, vega) in paths.iter().zip(expected) {
        assert_eq!(commands(path), commands(vega), "{path}");
        let ours = centred_numbers(path, cx, cy);
        let theirs = numbers(vega);
        assert_eq!(ours.len(), theirs.len(), "{path}");
        for (a, b) in ours.iter().zip(&theirs) {
            assert!((a - b).abs() < 0.01, "{path} vs {vega}");
        }
    }
    assert_raster_draws_slices(&spec);
}

#[test]
fn radius_aliases_fill_in_unset_radii() {
    let parsed = parse_both(&spec(r#"{"type":"arc","radius":90,"radius2":30}"#));
    let arc = geometry(&parsed);
    assert_eq!(arc.outer_radius, Some(90.0));
    assert_eq!(arc.inner_radius, 30.0);

    // As in Vega-Lite, the explicit radii win over the aliases.
    let parsed = parse_both(&spec(
        r#"{"type":"arc","innerRadius":20,"outerRadius":100,"radius":90,"radius2":30}"#,
    ));
    let arc = geometry(&parsed);
    assert_eq!(arc.outer_radius, Some(100.0));
    assert_eq!(arc.inner_radius, 20.0);
}

#[test]
fn null_properties_keep_the_defaults() {
    let spec = parse_both(&spec(
        r#"{"type":"arc","innerRadius":null,"outerRadius":null,"padAngle":null,"cornerRadius":null}"#,
    ));
    assert_eq!(geometry(&spec), VegaArcGeometry::default());
}

#[test]
fn invalid_properties_are_rejected_by_both_parsers() {
    for (props, key) in [
        (r#""innerRadius":-1"#, "mark.innerRadius"),
        (r#""outerRadius":"80""#, "mark.outerRadius"),
        (r#""radius":100001"#, "mark.radius"),
        (r#""radius2":-5"#, "mark.radius2"),
        (r#""padAngle":7"#, "mark.padAngle"),
        (r#""cornerRadius":-2"#, "mark.cornerRadius"),
    ] {
        let json = spec(&format!(r#"{{"type":"arc",{props}}}"#));
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(key), "{json}: {error}");
        }
        // The string is a type error for the typed schema too; the ranges live in the
        // JSON schema (see `the_json_schema_bounds_the_geometry`).
        if props.contains(r#""80""#) {
            assert!(
                serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
                "typed schema must also reject {json}"
            );
        }
    }
}

#[test]
fn the_json_schema_bounds_the_geometry() {
    let schema = serde_json::to_value(schemars::schema_for!(VegaLiteSpec)).unwrap();
    let properties = &schema["$defs"]["MarkArcObject"]["properties"];
    for key in [
        "innerRadius",
        "outerRadius",
        "radius",
        "radius2",
        "cornerRadius",
    ] {
        assert_eq!(properties[key]["minimum"], 0.0, "{key}");
        assert_eq!(properties[key]["maximum"], 100_000.0, "{key}");
    }
    assert_eq!(properties["padAngle"]["minimum"], 0.0);
    assert_eq!(properties["padAngle"]["maximum"], std::f64::consts::TAU);
}

#[test]
fn inner_radius_larger_than_outer_swaps_like_d3() {
    let swapped = parse_both(&spec(
        r#"{"type":"arc","innerRadius":120,"outerRadius":50}"#,
    ));
    let ordered = parse_both(&spec(
        r#"{"type":"arc","innerRadius":50,"outerRadius":120}"#,
    ));
    assert_eq!(
        slice_paths(&render_chart(&swapped)),
        slice_paths(&render_chart(&ordered))
    );
}

#[test]
fn concatenated_arcs_take_the_geometry_in_strict_mode() {
    let unit = r#"{"mark":{"type":"arc","innerRadius":40,"padAngle":0.05},"encoding":{
        "theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}"#;
    let json = format!(r#"{{"data":{{"values":{ROWS}}},"hconcat":[{unit},{unit}]}}"#);
    let spec = vegalite::parse(&json, true).unwrap_or_else(|error| panic!("{error}"));
    let svg = render_chart(&spec);
    assert_eq!(svg.matches("A 40 40 ").count(), 6, "{svg}");
}

#[test]
fn single_slice_donut_draws_a_full_annulus() {
    let json = r#"{"data":{"values":[{"c":"a","v":1}]},"mark":{"type":"arc","innerRadius":40,"outerRadius":80},
        "encoding":{"theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}"#;
    let spec = parse_both(json);
    let svg = render_chart(&spec);
    let paths = slice_paths(&svg);
    assert_eq!(paths.len(), 1);
    // d3-shape draws a full turn as two half-circle commands per ring.
    assert_eq!(commands(paths[0]), "MAAMAAZ", "{}", paths[0]);
}

#[test]
fn non_finite_geometry_falls_back_to_vega_defaults() {
    let plain = parse_both(&spec(r#""arc""#));
    let mut broken = plain.clone();
    if let ChartKind::Pie { vega, .. } = &mut broken.kind {
        *vega = Some(VegaArcGeometry {
            inner_radius: f64::NAN,
            outer_radius: Some(f64::INFINITY),
            pad_angle: f64::NEG_INFINITY,
            corner_radius: f64::NAN,
        });
    }
    assert_eq!(
        slice_paths(&render_chart(&broken)),
        slice_paths(&render_chart(&plain))
    );
}
