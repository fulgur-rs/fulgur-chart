//! Vega-Lite `arc` mark geometry: innerRadius, outerRadius, padAngle and cornerRadius.
#![cfg(feature = "vegalite")]

use fulgur_chart::frontend::vegalite;
use fulgur_chart::ir::{ChartKind, ChartSpec, VegaArcGeometry, VegaCompositionNode};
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
    match &spec.kind {
        ChartKind::Pie {
            vega: Some(geometry),
            ..
        } => geometry.clone(),
        ref other => panic!("expected a Vega-Lite arc, got {other:?}"),
    }
}

fn assert_default_mark(arc: &VegaArcGeometry) {
    assert_eq!(arc.inner_radius, 0.0);
    assert_eq!(arc.outer_radius, None);
    assert_eq!(arc.pad_angle, 0.0);
    assert_eq!(arc.corner_radius, 0.0);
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

/// Centre of the slices in the default 300x300 view.
const CENTRE: (f64, f64) = (158.0, 158.0);

/// Compare slice paths with Vega's, which Vega translates to the centre.
fn assert_matches_vega(paths: &[&str], expected: &[&str]) {
    assert_eq!(paths.len(), expected.len(), "{paths:?}");
    for (path, vega) in paths.iter().zip(expected) {
        assert_eq!(commands(path), commands(vega), "{path} vs {vega}");
        let ours = centred_numbers(path, CENTRE.0, CENTRE.1);
        let theirs = numbers(vega);
        assert_eq!(ours.len(), theirs.len(), "{path} vs {vega}");
        for (a, b) in ours.iter().zip(&theirs) {
            assert!((a - b).abs() < 0.01, "{path} vs {vega}");
        }
    }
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
    assert_default_mark(&geometry(&spec));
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
    // Half the 300x300 default view.
    assert!((radius - 150.0).abs() < 0.02, "radius {radius}");
    assert!(!svg.contains("stroke=\"#ffffff\""), "{svg}");
    assert_raster_draws_slices(&spec);
}

#[test]
fn donut_with_padding_and_corners_matches_vega() {
    let spec = parse_both(&spec(
        r#"{"type":"arc","innerRadius":50,"outerRadius":120,"padAngle":0.05,"cornerRadius":8}"#,
    ));
    let arc = geometry(&spec);
    assert_eq!(arc.inner_radius, 50.0);
    assert_eq!(arc.outer_radius, Some(120.0));
    assert_eq!(arc.pad_angle, 0.05);
    assert_eq!(arc.corner_radius, 8.0);
    let svg = render_chart(&spec);
    let paths = slice_paths(&svg);
    // Vega 6 / Vega-Lite 6.5 scenegraph paths of the same spec, relative to the centre.
    let expected = [
        "M94.879,-58.531A8,8,0,0,0,97.371,-70.135A120,120,0,0,0,12.053,-119.393A8,8,0,0,0,3.25,-111.434L3.25,-56.899A8,8,0,0,0,9.698,-49.05A50,50,0,0,1,37.63,-32.924A8,8,0,0,0,47.651,-31.264Z",
        "M3.25,111.434A8,8,0,0,0,12.053,119.393A120,120,0,0,0,109.424,-49.258A8,8,0,0,0,98.129,-52.903L50.9,-25.635A8,8,0,0,0,47.328,-16.127A50,50,0,0,1,9.698,49.05A8,8,0,0,0,3.25,56.899Z",
        "M-3.25,-111.434A8,8,0,0,0,-12.053,-119.393A120,120,0,0,0,-12.053,119.393A8,8,0,0,0,-3.25,111.434L-3.25,56.899A8,8,0,0,0,-9.698,49.05A50,50,0,0,1,-9.698,-49.05A8,8,0,0,0,-3.25,-56.899Z",
    ];
    assert_eq!(paths.len(), expected.len());
    assert_matches_vega(&paths, &expected);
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
    assert_default_mark(&geometry(&spec));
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
    // Optional properties with custom schemas stay optional.
    let required = |name: &str| schema["$defs"][name]["required"].clone();
    assert!(
        !required("VlRadiusScale")
            .as_array()
            .is_some_and(|keys| keys.iter().any(|key| key == "range"))
    );
    assert!(
        !required("MarkArcTextObject")
            .as_array()
            .is_some_and(|keys| keys.iter().any(|key| key == "fontSize"))
    );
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
    if let ChartKind::Pie {
        vega: Some(geometry),
        ..
    } = &mut broken.kind
    {
        geometry.inner_radius = f64::NAN;
        geometry.outer_radius = Some(f64::INFINITY);
        geometry.pad_angle = f64::NEG_INFINITY;
        geometry.corner_radius = f64::NAN;
    }
    assert_eq!(
        slice_paths(&render_chart(&broken)),
        slice_paths(&render_chart(&plain))
    );
}

const RADIAL_ROWS: &str =
    r#"[{"c":"a","v":1,"w":0.5},{"c":"b","v":2,"w":1},{"c":"c","v":3,"w":0}]"#;

fn radial(mark: &str, encoding: &str) -> String {
    format!(
        r#"{{"data":{{"values":{RADIAL_ROWS}}},"mark":{mark},"encoding":{{{encoding},
            "color":{{"field":"c","type":"nominal"}}}}}}"#
    )
}

fn render_paths(json: &str) -> Vec<String> {
    let svg = render_chart(&parse_both(json));
    slice_paths(&svg).into_iter().map(str::to_owned).collect()
}

fn assert_renders_like_vega(json: &str, expected: &[&str]) {
    let paths = render_paths(json);
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    assert_matches_vega(&paths, expected);
}

#[test]
fn radial_plot_matches_vega() {
    // The Vega-Lite radial plot example: stacked theta, sqrt radius from rangeMin, and a
    // mark innerRadius that wins over the scale baseline.
    assert_renders_like_vega(
        &radial(
            r#"{"type":"arc","innerRadius":20}"#,
            r#""theta":{"field":"v","type":"quantitative","stack":true},
               "radius":{"field":"v","scale":{"type":"sqrt","zero":true,"rangeMin":20,"rangeMax":150}}"#,
        ),
        &[
            "M82.321,-47.528A95.056,95.056,0,0,0,0,-95.056L0,-20A20,20,0,0,1,17.321,-10Z",
            "M0,126.145A126.145,126.145,0,0,0,109.244,-63.072L17.321,-10A20,20,0,0,1,0,20Z",
            "M0,-150A150,150,0,1,0,0,150L0,20A20,20,0,1,1,0,-20Z",
        ],
    );
}

#[test]
fn radius_without_theta_stacks_rings() {
    assert_renders_like_vega(
        &radial(
            r#""arc""#,
            r#""radius":{"field":"v","type":"quantitative","scale":{"rangeMax":150}}"#,
        ),
        &[
            "M0,-25A25,25,0,1,0,0,25A25,25,0,1,0,0,-25Z",
            "M0,-75A75,75,0,1,0,0,75A75,75,0,1,0,0,-75M0,-25A25,25,0,1,1,0,25A25,25,0,1,1,0,-25Z",
            "M0,-150A150,150,0,1,0,0,150A150,150,0,1,0,0,-150M0,-75A75,75,0,1,1,0,75A75,75,0,1,1,0,-75Z",
        ],
    );
}

#[test]
fn radius_unstacks_theta_and_radius2_sets_inner_radii() {
    // With radius, theta defaults to unstacked: every slice starts at 12 o'clock. Without
    // zero, the smallest value sits at the range start, and radius2 values below the
    // domain give negative radii that d3-shape collapses, as in Vega.
    assert_renders_like_vega(
        &radial(
            r#""arc""#,
            r#""theta":{"field":"v","type":"quantitative"},
               "radius":{"field":"v","type":"quantitative","scale":{"zero":false,"rangeMax":150}},
               "radius2":{"field":"w"}"#,
        ),
        &[
            "M0,0Z",
            "M-64.952,37.5A75,75,0,1,0,0,-75L0,0Z",
            "M0,-150A150,150,0,1,0,0,150A150,150,0,1,0,0,-150Z",
        ],
    );
}

#[test]
fn unstacked_theta_without_radius_starts_every_slice_at_twelve() {
    for stack in ["false", "null"] {
        let json = radial(
            r#"{"type":"arc","outerRadius":50}"#,
            &format!(r#""theta":{{"field":"v","type":"quantitative","stack":{stack}}}"#),
        );
        let paths = render_paths(&json);
        // The largest value sweeps a full turn; every arc ends at 12 o'clock.
        assert!(
            paths.iter().all(|path| path.contains(" 158 108")),
            "{paths:?}"
        );
    }
}

#[test]
fn default_radius_range_ends_at_the_view_radius() {
    let paths = render_paths(&radial(
        r#""arc""#,
        r#""theta":{"field":"v","type":"quantitative","stack":true},
           "radius":{"field":"v","type":"quantitative"}"#,
    ));
    // The largest value reaches min(width, height) / 2 of the plot area.
    assert!(paths[2].contains("A 150 150 "), "{paths:?}");
}

#[test]
fn invalid_radius_encodings_are_rejected() {
    for (encoding, message) in [
        (
            r#""theta":{"field":"v","type":"quantitative"},"radius2":{"field":"w"}"#,
            "encoding.radius2 needs encoding.radius",
        ),
        (
            r#""radius":{"field":"v"},"radius2":{"field":"w"}"#,
            "encoding.radius2 needs encoding.theta",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative"},"radius":{"field":"v","type":"nominal"}"#,
            "encoding.radius.type",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative"},"radius":{"field":"v","scale":{"type":"log"}}"#,
            "encoding.radius.scale.type",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative"},"radius":{"field":"v","scale":{"nice":true}}"#,
            "encoding.radius.scale.nice",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative"},"radius":{"field":"v","scale":{"range":[0,-1]}}"#,
            "encoding.radius.scale.range",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative","stack":"center"}"#,
            "encoding.theta.stack",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative","aggregate":"sum"},"radius":{"field":"v"}"#,
            "aggregate",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative"},"radius":{"field":"c"}"#,
            "encoding.radius.field",
        ),
    ] {
        let json = radial(r#""arc""#, encoding);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(message), "{json}: {error}");
        }
    }
}

#[test]
fn each_record_has_its_own_radius() {
    let json = r#"{"data":{"values":[{"c":"a","v":1},{"c":"a","v":2}]},"mark":"arc",
        "encoding":{"theta":{"field":"v","type":"quantitative"},"radius":{"field":"v","type":"quantitative"},
        "color":{"field":"c","type":"nominal"}}}"#;
    let slices = geometry(&parse_both(json)).slices;
    let outer: Vec<_> = slices.iter().map(|slice| slice.unwrap().outer).collect();
    assert_eq!(outer, [Some(0.5), Some(1.0)]);
}

#[test]
fn the_typed_schema_takes_the_radius_channels() {
    let schema = serde_json::to_value(schemars::schema_for!(VegaLiteSpec)).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(
        defs["VlRadiusScale"]["properties"]["rangeMax"]["maximum"],
        100_000.0
    );
    assert_eq!(
        defs["VlRadiusScale"]["properties"]["range"]["items"]["minimum"],
        0.0
    );
    for json in [
        radial(
            r#""arc""#,
            r#""theta":{"field":"v","type":"quantitative"},"radius":{"field":"v","type":"nominal"}"#,
        ),
        radial(
            r#""arc""#,
            r#""theta":{"field":"v","type":"quantitative","stack":"center"}"#,
        ),
        radial(
            r#""arc""#,
            r#""theta":{"field":"v"},"radius":{"field":"v","scale":{"type":"log"}}"#,
        ),
    ] {
        assert!(
            serde_json::from_str::<VegaLiteSpec>(&json).is_err(),
            "typed schema must reject {json}"
        );
    }
}

const ORDER_ROWS: &str = r#"[{"c":"b","v":2,"s":2,"e":3,"n":10},{"c":"a","v":1,"s":0,"e":1,"n":30},
    {"c":"c","v":3,"s":4,"e":6,"n":20}]"#;

fn ordered(encoding: &str) -> String {
    format!(
        r#"{{"data":{{"values":{ORDER_ROWS}}},"config":{{"view":{{"stroke":null}}}},
            "mark":{{"type":"arc","outerRadius":150}},
            "encoding":{{{encoding}}}}}"#
    )
}

/// Compare each slice with Vega's slice of the same fill.
fn assert_fills_like_vega(json: &str, expected: &[(&str, &str)]) {
    assert_fills_like_vega_at(json, expected, CENTRE);
}

fn assert_fills_like_vega_at(json: &str, expected: &[(&str, &str)], centre: (f64, f64)) {
    let svg = render_chart(&parse_both(json));
    let slices: Vec<(&str, &str)> = svg
        .split("<path d=\"")
        .skip(1)
        .map(|rest| {
            let d = &rest[..rest.find('"').unwrap()];
            let fill = rest.split("fill=\"").nth(1).unwrap();
            (d, &fill[..fill.find('"').unwrap()])
        })
        .collect();
    assert_eq!(slices.len(), expected.len(), "{svg}");
    for (vega, fill) in expected {
        let ours: Vec<&str> = slices
            .iter()
            .filter(|(_, ours)| ours == fill)
            .map(|(d, _)| *d)
            .collect();
        assert!(!ours.is_empty(), "no slice filled {fill}: {svg}");
        assert!(
            ours.iter().any(|d| {
                let a = centred_numbers(d, centre.0, centre.1);
                let b = numbers(vega);
                commands(d) == commands(vega)
                    && a.len() == b.len()
                    && a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.01)
            }),
            "{fill}: {ours:?} vs {vega}"
        );
    }
}

#[test]
fn slices_stack_by_color_value_whatever_the_color_sort() {
    // Vega-Lite sorts the stack by the color values ascending; color.sort only orders the
    // legend and the palette.
    assert_fills_like_vega(
        &ordered(
            r#""theta":{"field":"v","type":"quantitative"},
               "color":{"field":"c","type":"nominal","sort":"descending"}"#,
        ),
        &[
            ("M0,150A150,150,0,0,0,129.904,-75L0,0Z", "#f58518"),
            ("M129.904,-75A150,150,0,0,0,0,-150L0,0Z", "#e45756"),
            ("M0,-150A150,150,0,1,0,0,150L0,0Z", "#4c78a8"),
        ],
    );
}

#[test]
fn order_channel_sorts_the_stack() {
    assert_fills_like_vega(
        &ordered(
            r#""theta":{"field":"v","type":"quantitative"},"order":{"field":"n","sort":"descending"},
               "color":{"field":"c","type":"nominal"}"#,
        ),
        &[
            ("M0,-150A150,150,0,0,0,-129.904,75L0,0Z", "#f58518"),
            ("M129.904,-75A150,150,0,0,0,0,-150L0,0Z", "#4c78a8"),
            ("M-129.904,75A150,150,0,1,0,129.904,-75L0,0Z", "#e45756"),
        ],
    );
}

#[test]
fn theta2_spans_each_slice_without_stacking() {
    // The theta scale covers the theta field only (0 to 4 here), so theta2 can pass a
    // full turn.
    assert_fills_like_vega(
        &ordered(
            r#""theta":{"field":"s","type":"quantitative"},"theta2":{"field":"e"},
               "color":{"field":"c","type":"nominal"}"#,
        ),
        &[
            ("M0,150A150,150,0,0,1,-150,0L0,0Z", "#f58518"),
            ("M0,-150A150,150,0,0,1,150,0L0,0Z", "#4c78a8"),
            ("M0,-150A150,150,0,1,1,0,150L0,0Z", "#e45756"),
        ],
    );
}

#[test]
fn slices_without_color_stack_in_data_order_in_one_color() {
    let json = ordered(
        r#""theta":{"field":"v","type":"quantitative"},"x":{"field":"c","type":"nominal"}"#,
    );
    // No legend band. Like Vega-Lite, the nominal x gives a 60px wide view (three
    // 20px steps), so the centre sits 30px into it.
    assert_fills_like_vega_at(
        &json,
        &[
            ("M129.904,75A150,150,0,0,0,0,-150L0,0Z", "#4c78a8"),
            ("M0,150A150,150,0,0,0,129.904,75L0,0Z", "#4c78a8"),
            ("M0,-150A150,150,0,1,0,0,150L0,0Z", "#4c78a8"),
        ],
        (38.0, 158.0),
    );
    assert_eq!(parse_both(&json).legend, fulgur_chart::ir::LegendPos::None);
}

#[test]
fn invalid_theta2_and_order_are_rejected() {
    for (encoding, message) in [
        (
            r#""theta2":{"field":"e"},"color":{"field":"c","type":"nominal"}"#,
            "encoding.theta2 needs encoding.theta",
        ),
        (
            r#""theta":{"field":"s","type":"quantitative","stack":true},"theta2":{"field":"e"},
               "color":{"field":"c","type":"nominal"}"#,
            "encoding.theta.stack",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative"},"order":{"field":"n","sort":"up"},
               "color":{"field":"c","type":"nominal"}"#,
            "encoding.order.sort",
        ),
        (
            r#""theta":{"field":"v","type":"quantitative"},"order":{"field":"n","type":"geojson"},
               "color":{"field":"c","type":"nominal"}"#,
            "encoding.order.type",
        ),
        (
            r#""theta":{"field":"s","type":"quantitative"},"theta2":{"field":"c"},
               "color":{"field":"c","type":"nominal"}"#,
            "encoding.theta2.field",
        ),
    ] {
        let json = ordered(encoding);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(message), "{json}: {error}");
        }
    }
    // Every record of a color takes its own place in the order.
    let json = r#"{"data":{"values":[{"c":"a","v":1,"n":2},{"c":"a","v":3,"n":1}]},"mark":"arc",
        "encoding":{"theta":{"field":"v","type":"quantitative"},"order":{"field":"n","type":"quantitative"},
        "color":{"field":"c","type":"nominal"}}}"#;
    let turn = std::f64::consts::TAU;
    let expected = [(turn, 0.75 * turn), (0.75 * turn, 0.0)];
    assert_angles(&angles(&parse_both(json)), &expected, "order");
}

const LABEL_ROWS: &str = r#"[{"c":"a","v":12},{"c":"b","v":23},{"c":"c","v":47},{"c":"d","v":6}]"#;

fn labelled(encoding: &str, layers: &str) -> String {
    format!(r#"{{"data":{{"values":{LABEL_ROWS}}},"encoding":{{{encoding}}},"layer":[{layers}]}}"#)
}

fn labels(spec: &ChartSpec) -> Vec<fulgur_chart::ir::VegaArcLabel> {
    geometry(spec).labels
}

/// `(x, content)` of every text element.
fn texts(svg: &str) -> Vec<(f64, String)> {
    svg.split("<text x=\"")
        .skip(1)
        .map(|rest| {
            let x = rest[..rest.find('"').unwrap()].parse().unwrap();
            let content = &rest[rest.find('>').unwrap() + 1..rest.find("</text>").unwrap()];
            (x, content.to_string())
        })
        .collect()
}

#[test]
fn pie_labels_sit_at_slice_middles() {
    let json = labelled(
        r#""theta":{"field":"v","type":"quantitative","stack":true},
           "color":{"field":"c","type":"nominal","legend":null}"#,
        r#"{"mark":{"type":"arc","outerRadius":80}},
           {"mark":{"type":"text","radius":90},"encoding":{"text":{"field":"c","type":"nominal"}}}"#,
    );
    let spec = parse_both(&json);
    assert_eq!(spec.legend, fulgur_chart::ir::LegendPos::None);
    let labels = labels(&spec);
    let slices = geometry(&spec).slices;
    assert_eq!(labels.len(), 4);
    for (label, slice) in labels.iter().zip(&slices) {
        let slice = slice.expect("slice");
        assert!((label.angle - (slice.start_angle + slice.end_angle) / 2.0).abs() < 1e-12);
        assert_eq!(
            label.radius,
            fulgur_chart::ir::VegaLabelRadius::Pixels(90.0)
        );
        assert_eq!(label.size, 11.0);
    }
    assert_eq!(labels[0].text, "a");
    // Labels take their slice's color.
    assert_eq!(labels[1].fill, spec.series[0].fill_at(1));
    let svg = render_chart(&spec);
    assert_eq!(
        svg.matches("dominant-baseline=\"central\"").count(),
        4,
        "{svg}"
    );
}

#[test]
fn radial_labels_follow_the_radius_scale_like_vega() {
    let json = labelled(
        r#""theta":{"field":"v","type":"quantitative","stack":true},
           "radius":{"field":"v","scale":{"type":"sqrt","zero":true,"rangeMin":20,"rangeMax":150}},
           "color":{"field":"c","type":"nominal","legend":null}"#,
        r#"{"mark":{"type":"arc","innerRadius":20}},
           {"mark":{"type":"text","radiusOffset":10},"encoding":{"text":{"field":"v","type":"quantitative"}}}"#,
    );
    let svg = render_chart(&parse_both(&json));
    // Vega 6 text x positions, relative to the centre of its 300x300 view.
    let vega = [
        ("12", 39.750_169),
        ("23", 120.247_756),
        ("47", -137.602_278),
        ("6", -16.250_260),
    ];
    let texts = texts(&svg);
    assert_eq!(texts.len(), vega.len(), "{svg}");
    for ((x, content), (text, expected)) in texts.iter().zip(vega) {
        assert_eq!(content, text);
        assert!((x - CENTRE.0 - expected).abs() < 0.01, "{content}: {x}");
    }
}

#[test]
fn invalid_arc_text_layers_are_rejected() {
    let shared =
        r#""theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}"#;
    for (layers, message) in [
        (
            r#"{"mark":"arc"},{"mark":"text","encoding":{"theta":{"field":"c"},"text":{"field":"c"}}}"#,
            "layer[1].encoding.theta must use the arc layer's field",
        ),
        (
            r#"{"mark":"arc"},{"mark":"text","encoding":{"radius":{"field":"v"},"text":{"field":"c"}}}"#,
            "layer[1].encoding.radius must use the arc layer's field",
        ),
        (
            r#"{"mark":"arc"},{"mark":"text"}"#,
            "layer[1] needs exactly one of encoding.text and mark.text",
        ),
        (
            r#"{"mark":"arc"},{"mark":"text","data":{"values":[]},"encoding":{"text":{"field":"c"}}}"#,
            "layer[1] must use the arc layer's data",
        ),
        (
            r#"{"mark":"arc"},{"mark":{"type":"text","fontSize":0},"encoding":{"text":{"field":"c"}}}"#,
            "fontSize",
        ),
        (
            r#"{"mark":"arc","encoding":{"theta":{"field":"v","stack":false}}},{"mark":"text","encoding":{"theta":{"field":"v","stack":true},"text":{"field":"c"}}}"#,
            "must stack like the arc layer",
        ),
    ] {
        let json = labelled(shared, layers);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(message), "{json}: {error}");
        }
    }
    let json = labelled(
        shared,
        r#"{"mark":"arc"},{"mark":{"type":"text","strokeWidth":2},"encoding":{"text":{"field":"c"}}}"#,
    );
    let error = vegalite::parse(&json, true).expect_err(&json);
    assert!(error.contains("layer[1].mark.strokeWidth"), "{error}");
    vegalite::parse(&json, false).expect("lenient mode ignores unknown text properties");
    assert!(serde_json::from_str::<VegaLiteSpec>(&json).is_err());
    // The typed schema takes one arc and at least one text layer.
    for layers in [
        r#"{"mark":"arc"}"#,
        r#"{"mark":"arc"},{"mark":"arc"},{"mark":"text","encoding":{"text":{"field":"c"}}}"#,
    ] {
        let json = labelled(shared, layers);
        assert!(
            serde_json::from_str::<fulgur_chart::schema::vegalite::VlArcLayerSpec>(&json).is_err(),
            "{json}"
        );
    }
}

#[test]
fn arc_color_legends_take_their_properties() {
    let spec = parse_both(&spec(r#""arc""#).replace(
        r#""color":{"field":"c","type":"nominal"}"#,
        r#""color":{"field":"c","type":"nominal","legend":{"title":"Category","orient":"bottom"}}"#,
    ));
    assert_eq!(spec.legend, fulgur_chart::ir::LegendPos::Bottom);
    assert_eq!(spec.legend_title.as_deref(), Some("Category"));
}

#[test]
fn arc_labels_keep_to_the_text_budgets() {
    let shared =
        r#""theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}"#;
    let long = "x".repeat(4097);
    let json = labelled(
        shared,
        &format!(r#"{{"mark":"arc"}},{{"mark":{{"type":"text","text":"{long}"}}}}"#),
    );
    for strict in [false, true] {
        let error = vegalite::parse(&json, strict).expect_err("label over max_label_bytes");
        assert!(error.contains("max_label_bytes"), "{error}");
    }
    // Many layers repeating a literal within the per-label limit outgrow the total budget.
    let limits = fulgur_chart::guard::InputLimits {
        max_total_text_bytes: 1000,
        ..Default::default()
    };
    let text = format!(
        r#"{{"mark":{{"type":"text","text":"{}"}}}}"#,
        "y".repeat(100)
    );
    let layers = std::iter::once(r#"{"mark":"arc"}"#.to_string())
        .chain(std::iter::repeat_n(text, 4))
        .collect::<Vec<_>>()
        .join(",");
    let json = labelled(shared, &layers);
    let error = vegalite::parse_with_limits(&json, true, &limits).expect_err("total budget");
    assert!(error.contains("max_total_text_bytes"), "{error}");
    // Labels built straight into the IR are checked by the guard too.
    let mut spec = parse_both(&labelled(
        shared,
        r#"{"mark":"arc"},{"mark":{"type":"text","text":"ok"}}"#,
    ));
    if let ChartKind::Pie {
        vega: Some(geometry),
        ..
    } = &mut spec.kind
    {
        geometry.labels[0].text = long;
    }
    let error = fulgur_chart::guard::validate_spec(&spec, &Default::default())
        .expect_err("guard checks arc labels");
    assert!(error.contains("max_label_bytes"), "{error}");
}

#[test]
fn text_layers_take_the_shared_stack_order() {
    let shared = r#""theta":{"field":"v","type":"quantitative"},
        "color":{"field":"c","type":"nominal"},
        "order":{"field":"v","sort":"descending"}"#;
    let spec = parse_both(&labelled(
        shared,
        r#"{"mark":"arc"},{"mark":{"type":"text","radius":90},"encoding":{"text":{"field":"c"}}}"#,
    ));
    assert_eq!(labels(&spec).len(), 4);
    let json = labelled(
        shared,
        r#"{"mark":"arc"},{"mark":"text","encoding":{"order":{"field":"c"},"text":{"field":"c"}}}"#,
    );
    for strict in [false, true] {
        let error = vegalite::parse(&json, strict).expect_err(&json);
        assert!(
            error.contains("layer[1].encoding.order must use the arc layer's field"),
            "{error}"
        );
    }
}

#[test]
fn time_unit_colors_stack_by_date() {
    let json = r#"{"data":{"values":[
        {"d":"2024-01-15","v":1},{"d":"2024-02-15","v":2},{"d":"2024-03-15","v":3}]},
        "mark":"arc","encoding":{"theta":{"field":"v","type":"quantitative"},
        "color":{"field":"d","type":"ordinal","timeUnit":"month"}}}"#;
    let spec = parse_both(json);
    let slices = geometry(&spec).slices;
    let start = |index: usize| slices[index].expect("slice").start_angle;
    // January, February, March clockwise from 12 o'clock, not alphabetical labels.
    let mut by_start: Vec<usize> = (0..3).collect();
    by_start.sort_by(|a, b| start(*a).total_cmp(&start(*b)));
    let names: Vec<&str> = by_start
        .iter()
        .map(|index| spec.categories[*index].as_str())
        .collect();
    assert_eq!(names, ["Jan", "Feb", "Mar"], "{:?}", spec.categories);
}

#[test]
fn text_layers_take_shared_secondary_channels() {
    let rows = r#"[{"c":"a","s":0,"e":1,"r0":1,"r":3},{"c":"b","s":1,"e":3,"r0":2,"r":5}]"#;
    let shared = r#""theta":{"field":"s","type":"quantitative"},"theta2":{"field":"e"},
        "radius":{"field":"r","type":"quantitative"},"radius2":{"field":"r0"},
        "color":{"field":"c","type":"nominal"}"#;
    let json = format!(
        r#"{{"data":{{"values":{rows}}},"encoding":{{{shared}}},"layer":[{{"mark":"arc"}},
        {{"mark":"text","encoding":{{"text":{{"field":"c"}}}}}}]}}"#
    );
    let spec = parse_both(&json);
    assert_eq!(labels(&spec).len(), 2);
    let json = json.replace(
        r#"{"mark":"text","encoding":{"text":{"field":"c"}}}"#,
        r#"{"mark":"text","encoding":{"theta2":{"field":"s"},"text":{"field":"c"}}}"#,
    );
    for strict in [false, true] {
        let error = vegalite::parse(&json, strict).expect_err(&json);
        assert!(
            error.contains("layer[1].encoding.theta2 must use the arc layer's field"),
            "{error}"
        );
    }
}

#[test]
fn text_layers_before_the_arc_paint_under_the_slices() {
    let shared =
        r#""theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}"#;
    let text = r#"{"mark":{"type":"text","radius":20},"encoding":{"text":{"field":"c"}}}"#;
    let first_text_after_arcs = |layers: String| {
        let svg = render_chart(&parse_both(&labelled(shared, &layers)));
        let text = svg.find("dominant-baseline=\"central\"").expect("label");
        let arc = svg.find(" A ").expect("slice");
        text > arc
    };
    assert!(first_text_after_arcs(format!(r#"{{"mark":"arc"}},{text}"#)));
    assert!(!first_text_after_arcs(format!(
        r#"{text},{{"mark":"arc"}}"#
    )));
    let spec = parse_both(&labelled(shared, &format!(r#"{text},{{"mark":"arc"}}"#)));
    assert!(labels(&spec).iter().all(|label| label.below_arcs));
}

/// Category names of the arc slices in clockwise order.
fn clockwise(spec: &ChartSpec) -> Vec<String> {
    let slices = geometry(spec).slices;
    let mut order: Vec<usize> = (0..slices.len()).collect();
    order.sort_by(|a, b| {
        let start = |index: usize| slices[index].expect("slice").start_angle;
        start(*a).total_cmp(&start(*b))
    });
    order
        .into_iter()
        .map(|index| spec.categories[index].clone())
        .collect()
}

#[test]
fn time_unit_dates_follow_each_view() {
    let arc = |rows: &str| {
        format!(
            r#"{{"data":{{"values":{rows}}},"mark":"arc","encoding":{{
            "theta":{{"field":"v","type":"quantitative"}},
            "color":{{"field":"d","type":"ordinal","timeUnit":"month"}}}}}}"#
        )
    };
    let all = r#"[{"d":"2024-01-15","v":1},{"d":"2024-02-15","v":2},{"d":"2024-03-15","v":3}]"#;
    let json = format!(
        r#"{{"hconcat":[{},{}]}}"#,
        arc(r#"[{"d":"2024-03-15","v":1}]"#),
        arc(all)
    );
    let spec = vegalite::parse(&json, true).expect("hconcat of arcs");
    let ChartKind::VegaComposition(composition) = &spec.kind else {
        panic!("expected a composition");
    };
    let fulgur_chart::ir::VegaCompositionNode::Concat(concat) = composition.as_ref() else {
        panic!("expected an hconcat");
    };
    let fulgur_chart::ir::VegaCompositionNode::Unit(second) = &concat.children[1] else {
        panic!("expected a unit arc");
    };
    assert_eq!(clockwise(&second.spec), ["Jan", "Feb", "Mar"]);

    // A labelled pie keeps its dates too.
    let json = format!(
        r#"{{"data":{{"values":{all}}},"encoding":{{"theta":{{"field":"v","type":"quantitative"}},
        "color":{{"field":"d","type":"ordinal","timeUnit":"month"}}}},
        "layer":[{{"mark":"arc"}},{{"mark":{{"type":"text","radius":90}},"encoding":{{"text":{{"field":"v"}}}}}}]}}"#
    );
    assert_eq!(clockwise(&parse_both(&json)), ["Jan", "Feb", "Mar"]);
}

#[test]
fn huge_values_keep_finite_geometry() {
    // Two equal slices whose sum overflows still split the circle in half.
    let json = r#"{"data":{"values":[{"c":"a","v":1e308},{"c":"b","v":1e308}]},"mark":"arc",
        "encoding":{"theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}"#;
    let slices = geometry(&parse_both(json)).slices;
    for slice in &slices {
        let slice = slice.expect("slice");
        assert!(((slice.start_angle - slice.end_angle).abs() - std::f64::consts::PI).abs() < 1e-9);
    }
    // A radius domain spanning almost the whole f64 range maps its end to 1.
    let json = radial(
        r#""arc""#,
        r#""theta":{"field":"v","type":"quantitative","stack":true},
           "radius":{"field":"v","scale":{"domain":[-1e308,1e308]}}"#,
    )
    .replace(
        r#"{"c":"a","v":1,"w":0.5}"#,
        r#"{"c":"a","v":1e308,"w":0.5}"#,
    );
    let spec = parse_both(&json);
    let outer: Vec<f64> = geometry(&spec)
        .slices
        .iter()
        .filter_map(|slice| slice.and_then(|slice| slice.outer))
        .collect();
    assert!(outer.iter().all(|value| value.is_finite()), "{outer:?}");
    assert!(
        outer.iter().any(|value| (value - 1.0).abs() < 1e-12),
        "{outer:?}"
    );
    // Unstacked theta values spanning the whole f64 range still give two semicircles.
    let json = r#"{"data":{"values":[{"c":"a","v":-1e308},{"c":"b","v":1e308}]},"mark":"arc",
        "encoding":{"theta":{"field":"v","type":"quantitative","stack":false},
        "color":{"field":"c","type":"nominal"}}}"#;
    let slices = geometry(&parse_both(json)).slices;
    for slice in &slices {
        let slice = slice.expect("slice");
        assert!(slice.start_angle.is_finite() && slice.end_angle.is_finite());
        assert!(((slice.start_angle - slice.end_angle).abs() - std::f64::consts::PI).abs() < 1e-9);
    }
}

#[test]
fn overlapping_arcs_paint_in_data_order() {
    // `a` (a full circle) comes first in the data, so `b` stays visible on top of it in
    // Vega whatever order the colors sort in.
    for sort in ["ascending", "descending"] {
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"a","v":3}},{{"c":"b","v":1}}]}},"mark":"arc",
            "encoding":{{"theta":{{"field":"v","type":"quantitative","stack":false}},
            "color":{{"field":"c","type":"nominal","sort":"{sort}"}}}}}}"#
        );
        let svg = render_chart(&parse_both(&json));
        let paths = slice_paths(&svg);
        assert_eq!(paths.len(), 2, "{svg}");
        // The full circle of `a` (two arc commands) is painted first, `b` after it.
        assert_eq!(paths[0].matches(" A ").count(), 2, "{sort}: {svg}");
        assert_eq!(paths[1].matches(" A ").count(), 1, "{sort}: {svg}");
    }
}

#[test]
fn text_layers_inherit_the_top_level_data_not_the_arcs() {
    let json = r#"{"data":{"values":[{"c":"top","v":1}]},
        "encoding":{"theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}},
        "layer":[{"mark":"arc","data":{"values":[{"c":"arc","v":1}]}},
                 {"mark":"text","encoding":{"text":{"field":"c"}}}]}"#;
    for strict in [false, true] {
        let error = vegalite::parse(json, strict).expect_err(json);
        assert!(error.contains("must use the arc layer's data"), "{error}");
    }
}

#[test]
fn labels_paint_in_data_order() {
    for sort in ["ascending", "descending"] {
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"a","v":3}},{{"c":"b","v":1}}]}},
            "encoding":{{"theta":{{"field":"v","type":"quantitative","stack":false}},
            "color":{{"field":"c","type":"nominal","sort":"{sort}"}}}},
            "layer":[{{"mark":"arc"}},{{"mark":{{"type":"text","radius":0}},"encoding":{{"text":{{"field":"c"}}}}}}]}}"#
        );
        let texts: Vec<String> = labels(&parse_both(&json))
            .into_iter()
            .map(|label| label.text)
            .collect();
        assert_eq!(texts, ["a", "b"], "{sort}");
    }
}

#[test]
fn a_shared_text_channel_only_labels() {
    let json = labelled(
        r#""theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"},
           "text":{"field":"c","type":"nominal"}"#,
        r#"{"mark":"arc"},{"mark":{"type":"text","radius":90}}"#,
    );
    let spec = parse_both(&json);
    assert_eq!(labels(&spec)[0].text, "a");
}

#[test]
fn millisecond_time_units_stack_by_their_milliseconds() {
    let json = r#"{"data":{"values":[
        {"d":"2024-01-01T00:00:00.900Z","v":1},{"d":"2024-01-01T00:00:00.100Z","v":1},
        {"d":"2024-01-01T00:00:00.500Z","v":1}]},
        "mark":"arc","encoding":{"theta":{"field":"v","type":"quantitative"},
        "color":{"field":"d","type":"ordinal","timeUnit":"milliseconds"}}}"#;
    let spec = parse_both(json);
    let order = clockwise(&spec);
    let mut sorted = spec.categories.clone();
    sorted.sort_by_key(|label| label.parse::<u32>().unwrap_or(u32::MAX));
    assert_eq!(order, sorted, "{:?}", spec.categories);
}

#[test]
fn zero_slices_keep_their_text_labels() {
    // Vega keeps a zero-width arc at the stack boundary, so its label still renders.
    let json = r#"{"data":{"values":[{"c":"a","v":0},{"c":"b","v":1}]},
        "layer":[{"mark":"arc"},{"mark":{"type":"text","radius":60},"encoding":{"text":{"field":"c"}}}],
        "encoding":{"theta":{"field":"v","type":"quantitative","stack":true},
        "color":{"field":"c","type":"nominal"}}}"#;
    let spec = parse_both(json);
    let slice = geometry(&spec).slices[0].expect("zero slice");
    assert_eq!(slice.start_angle, slice.end_angle);
    let labels: Vec<String> = geometry(&spec)
        .labels
        .into_iter()
        .map(|label| label.text)
        .collect();
    assert_eq!(labels, ["a", "b"]);
}

#[test]
fn unstacked_records_of_one_category_overlap() {
    let json = r#"{"data":{"values":[{"c":"b","v":3},{"c":"a","v":1},{"c":"a","v":2}]},
        "mark":"arc","encoding":{"theta":{"field":"v","type":"quantitative","stack":false},
        "color":{"field":"c","type":"nominal"}}}"#;
    // The slices of a color are next to each other, but paint in data order.
    let spec = parse_both(json);
    let turn = std::f64::consts::TAU;
    let expected = [(turn / 3.0, 0.0), (turn / 1.5, 0.0), (turn, 0.0)];
    assert_angles(&angles(&spec), &expected, "unstacked");
    let arc = geometry(&spec);
    assert_eq!(arc.slice_categories, [0, 0, 1]);
    assert_eq!(arc.paint_order, [2, 0, 1]);
}

#[test]
fn unstacked_aggregates_and_counts_accept_repeated_categories() {
    // An explicit aggregate gives one value per slice, so repeated rows are fine.
    for theta in [
        r#"{"field":"v","type":"quantitative","aggregate":"sum","stack":false}"#,
        r#"{"aggregate":"count","stack":false}"#,
        r#"{"aggregate":"count","stack":true}"#,
    ] {
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"a","v":1}},{{"c":"a","v":2}},{{"c":"b","v":4}}]}},
            "mark":"arc","encoding":{{"theta":{theta},"color":{{"field":"c","type":"nominal"}}}}}}"#
        );
        let slices = geometry(&parse_both(&json)).slices;
        assert!(slices.iter().all(Option::is_some), "{theta}: {slices:?}");
    }
}

#[test]
fn text_layers_accept_a_shared_count_theta() {
    let json = r#"{"data":{"values":[{"c":"a"},{"c":"a"},{"c":"b"}]},
        "encoding":{"theta":{"aggregate":"count","type":"quantitative"},
        "color":{"field":"c","type":"nominal"}},
        "layer":[{"mark":"arc"},{"mark":{"type":"text","radius":60,"text":"x"}}]}"#;
    let spec = parse_both(json);
    assert_eq!(geometry(&spec).labels.len(), 2);
    // A text layer whose theta counts while the arc sums a field is still rejected.
    let json = r#"{"data":{"values":[{"c":"a","v":1},{"c":"b","v":2}]},
        "layer":[{"mark":"arc","encoding":{"theta":{"field":"v","type":"quantitative"},
        "color":{"field":"c","type":"nominal"}}},
        {"mark":{"type":"text","radius":60,"text":"x"},"encoding":{
        "theta":{"aggregate":"count","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}]}"#;
    let err = vegalite::parse(json, true).unwrap_err().to_string();
    assert!(err.contains("theta"), "{err}");
}

#[test]
fn rings_of_one_category_stack() {
    let json = r#"{"data":{"values":[{"c":"a","v":1},{"c":"a","v":2},{"c":"b","v":3}]},
        "mark":"arc","encoding":{"radius":{"field":"v","type":"quantitative"},
        "color":{"field":"c","type":"nominal"}}}"#;
    let slices = geometry(&parse_both(json)).slices;
    let rings: Vec<_> = slices.iter().map(|slice| slice.unwrap()).collect();
    let rings: Vec<_> = rings.iter().map(|ring| (ring.inner, ring.outer)).collect();
    let [third, half] = [1.0 / 6.0, 0.5];
    assert_eq!(
        rings,
        [
            (Some(0.0), Some(third)),
            (Some(third), Some(half)),
            (Some(half), Some(1.0))
        ]
    );
}

#[test]
fn a_field_named_count_is_not_a_count_theta() {
    let json = r#"{"data":{"values":[{"c":"a","count()":1},{"c":"b","count()":3}]},
        "layer":[{"mark":"arc","encoding":{"theta":{"field":"count()","type":"quantitative"},
        "color":{"field":"c","type":"nominal"}}},
        {"mark":{"type":"text","radius":60,"text":"x"},"encoding":{
        "theta":{"aggregate":"count","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}]}"#;
    let err = vegalite::parse(json, true).unwrap_err().to_string();
    assert!(err.contains("theta"), "{err}");
}

#[test]
fn colors_sort_by_the_radius_channel() {
    let sorts = [
        r#""-radius""#,
        r#"{"encoding":"radius","order":"descending"}"#,
    ];
    for sort in sorts {
        let json = format!(
            r#"{{"data":{{"values":[{{"c":"a","v":1,"w":1}},{{"c":"b","v":1,"w":3}}]}},
            "mark":"arc","encoding":{{"theta":{{"field":"v","type":"quantitative"}},
            "radius":{{"field":"w","type":"quantitative"}},
            "color":{{"field":"c","type":"nominal","sort":{sort}}}}}}}"#
        );
        let spec = parse_both(&json);
        assert_eq!(spec.categories, ["b", "a"], "{sort}");
    }
}

/// `(start, end)` of every slice.
fn angles(spec: &ChartSpec) -> Vec<(f64, f64)> {
    let slices = geometry(spec).slices;
    slices
        .iter()
        .map(|slice| slice.expect("slice"))
        .map(|slice| (slice.start_angle, slice.end_angle))
        .collect()
}

fn assert_angles(found: &[(f64, f64)], expected: &[(f64, f64)], what: &str) {
    assert_eq!(found.len(), expected.len(), "{what}");
    for (found, expected) in found.iter().zip(expected) {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(
            near(found.0, expected.0) && near(found.1, expected.1),
            "{what}: {found:?} {expected:?}"
        );
    }
}

#[test]
fn the_theta_scale_turns_values_into_angles() {
    use std::f64::consts::TAU;
    // Rows of 1, 2 and 3.
    let scaled = |theta: &str| {
        let theta = format!(r#""theta":{{"field":"v","type":"quantitative",{theta}}}"#);
        parse_both(
            &spec(r#""arc""#).replace(r#""theta":{"field":"v","type":"quantitative"}"#, &theta),
        )
    };
    for (theta, expected) in [
        (
            r#""scale":{"type":"linear","zero":true}"#,
            [(TAU / 6.0, 0.0), (TAU / 2.0, TAU / 6.0), (TAU, TAU / 2.0)],
        ),
        (
            r#""scale":{"range":[1,7]}"#,
            [(2.0, 1.0), (4.0, 2.0), (7.0, 4.0)],
        ),
        (
            r#""scale":{"range":[3,-3]}"#,
            [(2.0, 3.0), (0.0, 2.0), (-3.0, 0.0)],
        ),
        (
            r#""scale":{"range":[1,4],"rangeMin":0,"rangeMax":9}"#,
            [(1.5, 1.0), (2.5, 1.5), (4.0, 2.5)],
        ),
        (
            r#""scale":{"rangeMin":1,"rangeMax":4}"#,
            [(1.5, 1.0), (2.5, 1.5), (4.0, 2.5)],
        ),
        (
            r#""stack":"normalize","scale":{"domain":[0,2],"range":[0,6]}"#,
            [(0.5, 0.0), (1.5, 0.5), (3.0, 1.5)],
        ),
        (
            r#""stack":"normalize","scale":{"range":[0,6]}"#,
            [(1.0, 0.0), (3.0, 1.0), (6.0, 3.0)],
        ),
        (
            r#""scale":{"domain":[0,12],"range":[0,6]}"#,
            [(0.5, 0.0), (1.5, 0.5), (3.0, 1.5)],
        ),
        (r#""scale":null"#, [(1.0, 0.0), (3.0, 1.0), (6.0, 3.0)]),
        (
            r#""stack":null,"scale":{"range":[0,6]}"#,
            [(2.0, 0.0), (4.0, 0.0), (6.0, 0.0)],
        ),
        (
            r#""stack":null,"scale":{"range":[0,6],"zero":false}"#,
            [(0.0, 0.0), (3.0, 0.0), (6.0, 0.0)],
        ),
        (
            r#""stack":null,"scale":{"type":"sqrt","domain":[0,4],"range":[0,2]}"#,
            [(1.0, 0.0), (2.0_f64.sqrt(), 0.0), (3.0_f64.sqrt(), 0.0)],
        ),
        // Vega-Lite does not see the zero of a domain that runs downwards.
        (
            r#""stack":null,"scale":{"domain":[6,0],"range":[0,6]}"#,
            [(5.0, 0.0), (4.0, 0.0), (3.0, 0.0)],
        ),
    ] {
        assert_angles(&angles(&scaled(theta)), &expected, theta);
    }
    for (scale, message) in [
        (
            r#"{"range":[0,2000]}"#,
            "encoding.theta.scale.range must be an array of two numbers from -1000 to 1000",
        ),
        (r#"{"range":[0]}"#, "encoding.theta.scale.range"),
        (r#"{"rangeMin":"a"}"#, "encoding.theta.scale.rangeMin"),
        (r#"{"type":"log"}"#, "encoding.theta.scale.type"),
        (
            r#"{"nice":true}"#,
            "encoding.theta.scale.nice is not supported",
        ),
        (r#"{"domain":[0,1e-300]}"#, "angles that are too large"),
    ] {
        let theta = format!(r#""theta":{{"field":"v","type":"quantitative","scale":{scale}}}"#);
        let json =
            spec(r#""arc""#).replace(r#""theta":{"field":"v","type":"quantitative"}"#, &theta);
        for strict in [false, true] {
            let error = vegalite::parse(&json, strict).expect_err(&json);
            assert!(error.contains(message), "{error}");
        }
    }
}

#[test]
fn slices_stack_on_those_of_the_same_radius() {
    let json = r#"{"data":{"values":[{"c":"a","v":1,"r":5},{"c":"b","v":2,"r":9},{"c":"d","v":3,"r":5}]},
        "mark":"arc","encoding":{"theta":{"field":"v","type":"quantitative","stack":true,"scale":{"range":[0,4]}},
        "radius":{"field":"r","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}"#;
    let expected = [(1.0, 0.0), (2.0, 0.0), (4.0, 1.0)];
    assert_angles(&angles(&parse_both(json)), &expected, json);
}

#[test]
fn order_sorts_the_drawing_of_unstacked_slices() {
    let json = |stack: &str| {
        format!(
            r#"{{"data":{{"values":[{{"c":"a","v":1,"o":3}},{{"c":"b","v":2,"o":1}},{{"c":"d","v":3,"o":2}}]}},
        "mark":"arc","encoding":{{"theta":{{"field":"v","type":"quantitative","stack":{stack}}},
        "order":{{"field":"o","type":"quantitative"}},"color":{{"field":"c","type":"nominal"}}}}}}"#
        )
    };
    let order = |stack: &str| geometry(&parse_both(&json(stack))).paint_order;
    assert_eq!(order("null"), [1, 2, 0]);
    assert_eq!(order("true"), [0, 1, 2]);
}

#[test]
fn texts_on_arcs_only_stack_when_told_to() {
    // Rows of 12, 23, 47 and 6: 88 in all.
    let shared = |stack: &str, scale: &str| {
        let encoding = format!(
            r#""theta":{{"field":"v","type":"quantitative"{stack},"scale":{scale}}},"color":{{"field":"c","type":"nominal"}}"#
        );
        let layers = r#"{"mark":"arc"},{"mark":{"type":"text","radius":90},"encoding":{"text":{"field":"c"}}}"#;
        labels(&parse_both(&labelled(&encoding, layers)))
            .iter()
            .map(|label| label.angle)
            .collect::<Vec<f64>>()
    };
    let near = |found: Vec<f64>, expected: [f64; 4]| {
        assert_eq!(found.len(), 4);
        for (found, expected) in found.iter().zip(expected) {
            assert!((found - expected).abs() < 1e-9, "{found} {expected}");
        }
    };
    let scale = r#"{"range":[0,8.8]}"#;
    near(shared("", scale), [1.2, 2.3, 4.7, 0.6]);
    near(shared(r#","stack":true"#, scale), [0.6, 2.35, 5.85, 8.5]);
    // The middle of the values, not of the angles.
    let sqrt = r#"{"type":"sqrt","range":[0,8.8]}"#;
    let middle = |value: f64| (value / 88.0).sqrt() * 8.8;
    near(
        shared(r#","stack":true"#, sqrt),
        [middle(6.0), middle(23.5), middle(58.5), middle(85.0)],
    );
}

#[test]
fn layers_on_arcs_share_the_theta_scale() {
    let layers = |arc: &str, text: &str| {
        let theta =
            |scale: &str| format!(r#""theta":{{"field":"v","type":"quantitative"{scale}}}"#);
        labelled(
            r#""color":{"field":"c","type":"nominal"}"#,
            &format!(
                r#"{{"mark":"arc","encoding":{{{}}}}},{{"mark":{{"type":"text","text":"x"}},"encoding":{{{}}}}}"#,
                theta(arc),
                theta(text)
            ),
        )
    };
    let whole = |json: &str| angles(&parse_both(json))[3].0;
    let half = r#","scale":{"range":[0,3]}"#;
    assert!((whole(&layers("", half)) - 3.0).abs() < 1e-9);
    assert!((whole(&layers(half, "")) - 3.0).abs() < 1e-9);
    assert!((whole(&layers(half, r#","scale":{"range":[0,2]}"#)) - 3.0).abs() < 1e-9);
    for (arc, text) in [
        (
            r#","scale":{"domain":[0,90]}"#,
            r#","scale":{"domain":[0,99]}"#,
        ),
        (r#","scale":null"#, half),
        (half, r#","scale":null"#),
    ] {
        let json = layers(arc, text);
        let error = vegalite::parse(&json, false).expect_err(&json);
        assert!(error.contains("theta.scale"), "{error}");
    }
}

#[test]
fn negative_values_stack_below_zero() {
    let json = |stack: &str, value: i32| {
        format!(
            r#"{{"data":{{"values":[{{"c":"a","v":4}},{{"c":"b","v":-3}},{{"c":"d","v":2}},{{"c":"d","v":{value}}}]}},
        "mark":"arc","encoding":{{"theta":{{"field":"v","type":"quantitative","stack":{stack},"scale":{{"range":[0,9]}}}},
        "color":{{"field":"c","type":"nominal"}}}}}}"#
        )
    };
    let zero = angles(&parse_both(&json("true", 0)));
    assert_angles(
        &zero,
        &[(7.0, 3.0), (0.0, 3.0), (9.0, 7.0), (9.0, 9.0)],
        "zero",
    );
    let share = angles(&parse_both(&json("\"normalize\"", 0)));
    assert_angles(
        &share,
        &[(4.0, 0.0), (7.0, 4.0), (9.0, 7.0), (9.0, 9.0)],
        "normalize",
    );
    // A category may have values on both sides: -4 to 6 here.
    let mixed = angles(&parse_both(&json("true", -1)));
    let expected = [(7.2, 3.6), (0.9, 3.6), (9.0, 7.2), (0.0, 0.9)];
    assert_angles(&mixed, &expected, "mixed");
}

#[test]
fn texts_on_arcs_take_the_options_of_the_shared_theta() {
    let theta = r#""theta":{"field":"v","type":"quantitative","stack":true,"scale":{"range":[0,8.8]}},"color":{"field":"c","type":"nominal"}"#;
    let layers = |text: &str| {
        labelled(
            theta,
            &format!(
                r#"{{"mark":"arc"}},{{"mark":{{"type":"text","radius":90}},"encoding":{{"text":{{"field":"c"}}{text}}}}}"#
            ),
        )
    };
    let own = parse_both(&layers(r#","theta":{"field":"v"}"#));
    assert_eq!(labels(&own), labels(&parse_both(&layers(""))));
    assert!((labels(&own)[0].angle - 0.6).abs() < 1e-9);
    // Without a scale, Vega gives stacked texts no angle.
    let raw = layers("").replace(r#""scale":{"range":[0,8.8]}"#, r#""scale":null"#);
    assert_eq!(labels(&parse_both(&raw))[2].angle, 0.0);
    let gap = raw.replace(r#""v":23"#, r#""v":null"#);
    let error = vegalite::parse(&gap, false).expect_err(&gap);
    assert!(error.contains("needs a value in every record"), "{error}");
}

#[test]
fn texts_that_stack_in_another_order_are_rejected() {
    let theta = r#""theta":{"field":"v","type":"quantitative","stack":true}"#;
    let color = r#""color":{"field":"c","type":"nominal"}"#;
    let json = |arc: &str, text: &str| {
        labelled(
            theta,
            &format!(
                r#"{{"mark":"arc","encoding":{{{color}{arc}}}}},{{"mark":{{"type":"text","radius":90}},"encoding":{{{text}}}}}"#
            ),
        )
    };
    let name = r#""text":{"field":"c"}"#;
    assert_eq!(labels(&parse_both(&json("", name))).len(), 4);
    for (arc, text) in [
        ("", r#""text":{"field":"v"}"#),
        ("", r#""text":{"value":"z"}"#),
        (r#","order":{"field":"v","type":"quantitative"}"#, name),
    ] {
        let json = json(arc, text);
        let error = vegalite::parse(&json, false).expect_err(&json);
        assert!(error.contains("must repeat the color and order"), "{error}");
    }
    let share = labelled(
        &format!("{theta},{color}").replace("true", r#""normalize""#),
        r#"{"mark":"arc"},{"mark":{"type":"text","text":"x"},"encoding":{"theta":{"field":"v","stack":false}}}"#,
    );
    let error = vegalite::parse(&share, false).expect_err(&share);
    assert!(error.contains("must stack like the arc layer"), "{error}");
}

#[test]
fn texts_on_arcs_keep_a_shared_constant_and_write_numbers_as_vega_does() {
    let json = |shared: &str, text: &str| {
        format!(
            r#"{{"data":{{"values":[{{"c":"a","v":-3}},{{"c":"b","v":1234567}}]}},"encoding":{{"theta":{{"field":"v","type":"quantitative","stack":true}},"color":{{"field":"c","type":"nominal"}}{shared}}},"layer":[{{"mark":"arc"}},{{"mark":{{"type":"text","radius":90}},"encoding":{{"text":{text}}}}}]}}"#
        )
    };
    let texts = |json: &str| -> Vec<String> {
        labels(&parse_both(json))
            .iter()
            .map(|label| label.text.clone())
            .collect()
    };
    let shared = json(r#","text":{"value":"x"}"#, r#"{"field":"c"}"#);
    assert_eq!(texts(&shared), ["x", "x"]);
    let numbers = json("", r#"{"field":"v","type":"quantitative"}"#);
    assert_eq!(texts(&numbers), ["\u{2212}3", "1234567"]);
    let names = json("", r#"{"field":"v","type":"nominal"}"#);
    assert_eq!(texts(&names), ["-3", "1234567"]);
}

#[test]
fn the_same_order_may_be_written_in_two_ways() {
    let json = |sort: &str| {
        format!(
            r#"{{"data":{{"values":[{{"c":"a","v":3}},{{"c":"b","v":1}}]}},"encoding":{{"theta":{{"field":"v","type":"quantitative","stack":true}},"color":{{"field":"c","type":"nominal"}}}},"layer":[{{"mark":"arc","encoding":{{"order":{{"field":"v","type":"quantitative"}}}}}},{{"mark":{{"type":"text","radius":90}},"encoding":{{"text":{{"field":"c"}},"order":{{"field":"v","type":"quantitative","sort":"{sort}"}}}}}}]}}"#
        )
    };
    assert_eq!(labels(&parse_both(&json("ascending"))).len(), 2);
    let json = json("descending");
    let error = vegalite::parse(&json, false).expect_err(&json);
    assert!(error.contains("must repeat the color and order"), "{error}");
}

#[test]
fn shares_do_not_depend_on_the_values_at_other_radii() {
    let spec = parse_both(
        r#"{"data":{"values":[{"c":"a","v":1e308,"r":5},{"c":"b","v":1e308,"r":5},{"c":"d","v":1e-300,"r":9}]},"mark":"arc","encoding":{"theta":{"field":"v","type":"quantitative","stack":"normalize"},"radius":{"field":"r","type":"quantitative"},"color":{"field":"c","type":"nominal"}}}"#,
    );
    let slices = geometry(&spec).slices;
    let turns: Vec<f64> = slices
        .iter()
        .map(|slice| {
            let slice = slice.as_ref().unwrap();
            (slice.end_angle - slice.start_angle).abs() / std::f64::consts::TAU
        })
        .collect();
    assert_eq!(turns, [0.5, 0.5, 1.0]);
}

#[test]
fn a_nearly_full_slice_keeps_its_place() {
    let render = |values: &str, scale: &str| {
        render_chart(&parse_both(&format!(
            r#"{{"data":{{"values":[{{"c":"a","v":1}},{{"c":"b","v":{values}}}]}},"mark":"arc","encoding":{{"theta":{{"field":"v","type":"quantitative"{scale}}},"color":{{"field":"c","type":"nominal"}}}}}}"#
        )))
    };
    let size = |svg: &str| svg[..svg.find('>').unwrap()].to_owned();
    let expected = size(&render("3", ""));
    for scale in [
        "",
        r#","scale":{"range":[0.7854,7.068585]}"#,
        r#","scale":{"range":[-0.7854,5.497785]}"#,
    ] {
        for value in ["5000", "20000", "100000", "1000000"] {
            // Its rounded ends are close or equal, so it takes two arcs.
            let svg = render(value, scale);
            let arcs: Vec<usize> = slice_paths(&svg)
                .iter()
                .map(|path| path.matches('A').count())
                .collect();
            assert_eq!(arcs, [1, 2], "{svg}");
            assert_eq!(size(&svg), expected, "{value} {scale}");
        }
    }
}

/// The `fill`, `fill-opacity`, `stroke`, `stroke-width` and `stroke-opacity` of each slice.
fn slice_looks(json: &str) -> Vec<[Option<String>; 5]> {
    let svg = render_chart(&parse_both(json));
    let marks = svg.split("<path d=\"").skip(1);
    marks
        .map(|rest| {
            let tag = &rest[..rest.find("/>").expect("an empty element")];
            [
                "fill",
                "fill-opacity",
                "stroke",
                "stroke-width",
                "stroke-opacity",
            ]
            .map(|name| {
                let value = tag.split(&format!(" {name}=\"")).nth(1)?;
                Some(value[..value.find('"')?].to_owned())
            })
        })
        .collect()
}

/// A pie of two slices without the outline of its view.
fn looking(mark: &str, encoding: &str, config: &str) -> String {
    format!(
        r#"{{"data":{{"values":[{{"c":"a","v":1}},{{"c":"b","v":2}}]}},
        "config":{{"view":{{"stroke":null}}{config}}},"mark":{{"type":"arc"{mark}}},
        "encoding":{{"theta":{{"field":"v","type":"quantitative"}}{encoding}}}}}"#
    )
}

#[test]
fn arcs_take_their_looks_from_the_mark_the_encoding_and_the_config() {
    const COLOR: &str = r#","color":{"field":"c","type":"nominal","legend":null}"#;
    let text = |value: &str| Some(value.to_owned());
    // The mark, more channels, more config, and the look of the first slice.
    for (mark, encoding, config, expected) in [
        (
            r##","stroke":"#fff""##,
            COLOR.to_owned(),
            "",
            [text("#4c78a8"), None, text("#ffffff"), text("1"), None],
        ),
        (
            "",
            COLOR.to_owned(),
            r#","arc":{"stroke":"white","strokeWidth":2}"#,
            [text("#4c78a8"), None, text("#ffffff"), text("2"), None],
        ),
        (
            r#","fill":"red","stroke":"black","strokeOpacity":0.5"#,
            COLOR.to_owned(),
            "",
            [
                text("#ff0000"),
                None,
                text("#000000"),
                text("1"),
                text("0.5"),
            ],
        ),
        (
            "",
            format!(
                r#"{COLOR},"stroke":{{"value":"black"}},"strokeWidth":{{"value":3}},"fillOpacity":{{"value":0.25}}"#
            ),
            "",
            [
                text("#4c78a8"),
                text("0.25"),
                text("#000000"),
                text("3"),
                None,
            ],
        ),
        (
            r#","filled":false"#,
            COLOR.to_owned(),
            "",
            [text("none"), None, text("#4c78a8"), text("1"), None],
        ),
        (
            "",
            r#","color":{"value":"red"}"#.to_owned(),
            "",
            [text("#ff0000"), None, text("none"), None, None],
        ),
    ] {
        let json = looking(mark, &encoding, config);
        let looks = slice_looks(&json);
        assert_eq!(looks.len(), 2, "{json}");
        assert_eq!(looks[0], expected, "{json}");
    }
}

#[test]
fn the_legend_of_hollow_arcs_is_outlined() {
    let color = r#","color":{"field":"c","type":"nominal"}"#;
    let symbols = |mark: &str, config: &str| {
        let svg = render_chart(&parse_both(&looking(mark, color, config)));
        let symbols: Vec<String> = svg
            .split("<circle ")
            .skip(1)
            .map(|part| part[..part.find("/>").unwrap()].to_owned())
            .collect();
        assert_eq!(symbols.len(), 2, "{svg}");
        symbols
    };
    let hollow = symbols(r#","filled":false"#, "");
    assert!(
        hollow[0].contains(r##"stroke="#4c78a8" stroke-width="1.5" fill-opacity="0""##),
        "{hollow:?}"
    );
    let solid = symbols("", "");
    assert!(
        solid[0].contains(r##"fill="#4c78a8""##) && !solid[0].contains("fill-opacity"),
        "{solid:?}"
    );
}

#[test]
fn colored_labels_paint_the_legend_of_hollow_arcs_too() {
    let symbol = |arc: &str, text: &str, color: &str| {
        let theta = r#""theta":{"field":"v","type":"quantitative"}"#;
        let svg = render_chart(&parse_both(&format!(
            r#"{{"data":{{"values":[{{"c":"a","v":1}},{{"c":"b","v":2}}]}},"layer":[
            {{"mark":{{"type":"arc"{arc}}},"encoding":{{{theta},"color":{{"field":"c","type":"nominal"}}}}}},
            {{"mark":{{"type":"text","radius":160{text}}},"encoding":{{{theta},"text":{{"field":"c"}}{color}}}}}]}}"#
        )));
        let part = svg.split("<circle ").nth(1).expect("a legend");
        let part = &part[..part.find("/>").unwrap()];
        let hollow = part.contains(r#"fill-opacity="0""#);
        (!hollow, part.contains(r##"stroke="#4c78a8""##))
    };
    let color = r#","color":{"field":"c","type":"nominal"}"#;
    let hollow = r#","filled":false"#;
    // Whether the first color fills and outlines the symbol, as in Vega.
    assert_eq!(symbol(hollow, "", color), (true, true));
    // `mark.fill` paints the labels, but not the legend.
    assert_eq!(symbol(hollow, r#","fill":"red""#, color), (true, true));
    assert_eq!(symbol("", "", color), (true, false));
    assert_eq!(symbol(hollow, "", ""), (false, true));
    assert_eq!(
        symbol(hollow, "", r#","color":{"value":"red"}"#),
        (false, true)
    );
}

#[test]
fn an_outline_makes_room_for_its_miters() {
    let size = |mark: &str| {
        let svg = render_chart(&parse_both(&looking(
            mark,
            r#","color":{"value":"red"}"#,
            "",
        )));
        let width = svg.split("width=\"").nth(1).unwrap();
        width[..width.find('"').unwrap()].parse::<f64>().unwrap()
    };
    // Vega counts four half-widths on each side.
    assert_eq!(
        size(r#","stroke":"black","strokeWidth":10"#),
        size("") + 40.0
    );
}

#[test]
fn records_without_a_color_are_slices_of_the_default_color() {
    let rows = r#"[{"v":1},{"v":1},{"v":2}]"#;
    let json = |theta: &str| {
        format!(
            r#"{{"data":{{"values":{rows}}},"mark":"arc","encoding":{{"theta":{{"field":"v","type":"quantitative"{theta}}}}}}}"#
        )
    };
    let turn = std::f64::consts::TAU;
    let spec = parse_both(&json(""));
    let expected = [
        (0.25 * turn, 0.0),
        (0.5 * turn, 0.25 * turn),
        (turn, 0.5 * turn),
    ];
    assert_angles(&angles(&spec), &expected, "records");
    assert_eq!(spec.legend, fulgur_chart::ir::LegendPos::None);
    let whole = angles(&parse_both(&json(r#","aggregate":"sum""#)));
    assert_angles(&whole, &[(turn, 0.0)], "aggregate");
}

#[test]
fn a_shared_radius_scale_takes_all_facets() {
    let json = |resolve: &str| {
        format!(
            r#"{{"data":{{"values":[{{"g":"x","v":1,"r":1}},{{"g":"y","v":1,"r":4}}]}},"mark":"arc",
            "encoding":{{"column":{{"field":"g","type":"nominal"}},"theta":{{"field":"v","type":"quantitative"}},
            "radius":{{"field":"r","type":"quantitative"}}}}{resolve}}}"#
        )
    };
    let outer = |json: &str| -> Vec<Option<f64>> {
        let ChartKind::VegaComposition(root) = parse_both(json).kind else {
            panic!("facets: {json}");
        };
        let VegaCompositionNode::Concat(facets) = *root else {
            panic!("facets: {json}");
        };
        let views = facets.children.iter().map(|view| match view {
            VegaCompositionNode::Unit(leaf) => geometry(&leaf.spec).slices[0],
            other => panic!("a view: {other:?}"),
        });
        views.map(|slice| slice.unwrap().outer).collect()
    };
    assert_eq!(outer(&json("")), [Some(0.25), Some(1.0)]);
    // Records that are not drawn do not count.
    let hidden = json("").replace(
        r#""r":4}"#,
        r#""r":4},{"g":"y","v":null,"r":8},{"g":"z","v":null,"r":9}"#,
    );
    assert_eq!(outer(&hidden), [Some(0.25), Some(1.0)]);
    let own = json(r#","resolve":{"scale":{"radius":"independent"}}"#);
    let error = vegalite::parse(&own, false).expect_err(&own);
    assert!(error.contains("resolve.scale.radius"), "{error}");
}

#[test]
fn labels_of_one_color_stack_by_what_they_write() {
    // Vega-Lite sorts the slices by color and data, the texts by color and text.
    let json = |color: &str, order: &str| {
        format!(
            r#"{{"data":{{"values":[{{"c":"a","v":3}},{{"c":"b","v":4}},{{"c":"a","v":1}}]}},
            "encoding":{{"theta":{{"field":"v","type":"quantitative","stack":true}}{color}{order}}},
            "layer":[{{"mark":"arc"}},{{"mark":{{"type":"text","radius":90}},
            "encoding":{{"text":{{"field":"v","type":"quantitative"}}}}}}]}}"#
        )
    };
    let turn = std::f64::consts::TAU;
    let color = r#","color":{"field":"c","type":"nominal"}"#;
    let listed = r#","color":{"field":"c","type":"nominal","scale":{"domain":["b","a"]}}"#;
    let order = r#","order":{"field":"c","type":"nominal"}"#;
    // In eighths of a turn, of the texts 3, 4 and 1.
    for (json, places) in [
        (json(color, ""), [2.5, 6.0, 0.5]),
        (json(color, order), [1.5, 6.0, 3.5]),
        (json(listed, ""), [1.5, 6.0, 3.5]),
        (json("", ""), [2.5, 6.0, 0.5]),
        (json(r#","color":{"value":"red"}"#, ""), [2.5, 6.0, 0.5]),
    ] {
        let labels = labels(&parse_both(&json));
        let texts: Vec<_> = labels.iter().map(|label| label.text.as_str()).collect();
        assert_eq!(texts, ["3", "4", "1"], "{json}");
        for (label, eighths) in labels.iter().zip(places) {
            let expected = eighths * turn / 8.0;
            assert!((label.angle - expected).abs() < 1e-9, "{json}: {label:?}");
        }
    }
}

#[test]
fn label_colors_come_from_the_fill_the_encoding_and_the_color() {
    let shared =
        r#""theta":{"field":"v","type":"quantitative"},"color":{"field":"c","type":"nominal"}"#;
    let fill = |mark: &str, color: &str| {
        let layers = format!(
            r#"{{"mark":"arc"}},{{"mark":{{"type":"text","text":"x"{mark}}},"encoding":{{{color}}}}}"#
        );
        let color = labels(&parse_both(&labelled(shared, &layers)))[0].fill;
        (color.r, color.g, color.b)
    };
    let red = r#""color":{"value":"red"}"#;
    assert_eq!(fill(r#","fill":"blue""#, red), (0, 0, 255));
    assert_eq!(fill(r#","fill":"blue""#, ""), (0, 0, 255));
    assert_eq!(fill(r#","color":"blue""#, red), (255, 0, 0));
    assert_eq!(fill(r#","color":"blue""#, ""), (76, 120, 168));
}

#[test]
fn labels_leave_out_the_records_that_are_not_drawn() {
    let json = r#"{"data":{"values":[{"c":"a","v":3,"t":"p"},{"c":"a","v":null,"t":"no"},{"c":"b","v":2,"t":"q"}]},
        "encoding":{"theta":{"field":"v","type":"quantitative","stack":true},"color":{"field":"c","type":"nominal"}},
        "layer":[{"mark":"arc"},{"mark":{"type":"text","radius":90},"encoding":{"text":{"field":"t","type":"nominal"}}}]}"#;
    let spec = parse_both(json);
    assert_eq!(geometry(&spec).slices.len(), 2);
    let labels = labels(&spec);
    let texts: Vec<_> = labels.iter().map(|label| label.text.as_str()).collect();
    assert_eq!(texts, ["p", "q"]);
}

#[test]
fn missing_values_come_first_in_a_stack() {
    let turn = std::f64::consts::TAU;
    let json = |sort: &str| {
        format!(
            r#"{{"data":{{"values":[{{"c":"a","v":1,"o":2}},{{"c":"a","v":2,"o":null}},{{"c":"b","v":3,"o":1}}]}},
            "mark":"arc","encoding":{{"theta":{{"field":"v","type":"quantitative"}},"color":{{"field":"c","type":"nominal"}},
            "order":{{"field":"o","type":"quantitative"{sort}}}}}}}"#
        )
    };
    // In sixths of a turn: the order values are 2, null and 1.
    let sixths = |ends: [(f64, f64); 3]| ends.map(|(a, b)| (a * turn / 6.0, b * turn / 6.0));
    let up = angles(&parse_both(&json("")));
    assert_angles(
        &up,
        &sixths([(6.0, 5.0), (2.0, 0.0), (5.0, 2.0)]),
        "ascending",
    );
    let down = angles(&parse_both(&json(r#","sort":"descending""#)));
    assert_angles(
        &down,
        &sixths([(1.0, 0.0), (6.0, 4.0), (4.0, 1.0)]),
        "descending",
    );
}

#[test]
fn rings_of_all_facets_share_the_largest_stack() {
    let json = r#"{"data":{"values":[{"g":"x","r":2},{"g":"x","r":3},{"g":"y","r":1}]},"mark":"arc",
        "encoding":{"column":{"field":"g","type":"nominal"},"radius":{"field":"r","type":"quantitative"}}}"#;
    let ChartKind::VegaComposition(root) = parse_both(json).kind else {
        panic!("facets");
    };
    let VegaCompositionNode::Concat(facets) = *root else {
        panic!("facets");
    };
    let VegaCompositionNode::Unit(last) = &facets.children[1] else {
        panic!("a view");
    };
    let ring = geometry(&last.spec).slices[0].unwrap();
    assert_eq!((ring.inner, ring.outer), (Some(0.0), Some(0.2)));
}

#[test]
fn a_missing_color_comes_first_in_a_stack() {
    let turn = std::f64::consts::TAU;
    let encoding = r#""encoding":{"theta":{"field":"v","type":"quantitative","stack":true},"color":{"field":"c","type":"nominal"}}"#;
    for colors in [[r#""b""#, r#""a""#], ["2", "1"]] {
        let missing = [r#""c":null,"#, ""];
        for missing in missing {
            let data = format!(
                r#""data":{{"values":[{{"c":{},"v":1}},{{{missing}"v":2}},{{"c":{},"v":3}}]}}"#,
                colors[0], colors[1]
            );
            let unit = format!(r#"{{{data},"mark":"arc",{encoding}}}"#);
            let layer = format!(
                r#"{{{data},{encoding},"layer":[{{"mark":"arc"}},{{"mark":{{"type":"text","text":"x","radius":90}}}}]}}"#
            );
            for json in [unit, layer] {
                let mut found = angles(&parse_both(&json));
                found.sort_by(|a, b| a.0.total_cmp(&b.0));
                let sixths = [(2.0, 0.0), (5.0, 2.0), (6.0, 5.0)];
                let expected = sixths.map(|(start, end)| (start * turn / 6.0, end * turn / 6.0));
                assert_angles(&found, &expected, &json);
            }
        }
    }
}
